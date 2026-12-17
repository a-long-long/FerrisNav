// Android GMS FusedLocationProvider 的 Rust 封装。
// 仅在 target_os = "android" 下编译；桌面端此模块为空。
//
// 架构：Kotlin 只剩最小壳（Context / 权限请求 / LocationCallback shim），
// 定位逻辑全部在 Rust 侧通过 jni crate 直接调 GMS API。
//
// 调用链：
//   Kotlin LocationCallback.onLocationResult()
//     → native_on_location_result(lat, lon, speed, accuracy)  [JNI]
//     → Rust GmsLocationClient::on_location()
//     → MobileEngine::tick() + voice_queue

#![cfg(target_os = "android")]

use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jdouble, jfloat, jint, jlong};
use jni::JNIEnv;
use std::sync::Mutex;

/// Rust 侧 GMS 定位客户端状态。
///
/// 保存 FusedLocationProviderClient 的全局引用（避免被 GC），
/// 以及最近一次定位结果。
pub struct GmsLocationClient {
    /// FusedLocationProviderClient 实例的全局引用
    client: Option<jni::objects::GlobalRef>,
    /// LocationCallback shim 的全局引用（Kotlin 侧实现类）
    callback: Option<jni::objects::GlobalRef>,
    /// 最近一次定位
    last_location: Option<(f64, f64, f32, f32)>,
    /// 是否已启动
    started: bool,
}

impl Default for GmsLocationClient {
    fn default() -> Self {
        Self::new()
    }
}

impl GmsLocationClient {
    pub fn new() -> Self {
        Self {
            client: None,
            callback: None,
            last_location: None,
            started: false,
        }
    }

    /// 启动定位更新。
    ///
    /// # 参数
    /// - `env`: JNI 环境
    /// - `context`: Android Context（Activity 或 Service）
    /// - `interval_ms`: 更新间隔（默认 1000ms）
    ///
    /// # 返回
    /// Ok(()) 成功；Err 描述失败原因。
    pub fn start(
        &mut self,
        env: &mut JNIEnv,
        context: &JObject,
        interval_ms: jlong,
    ) -> Result<(), String> {
        if self.started {
            return Ok(());
        }

        // 1. 获取 FusedLocationProviderClient
        let services_class = env
            .find_class("com/google/android/gms/location/LocationServices")
            .map_err(|e| format!("find LocationServices: {e}"))?;

        let client = env
            .call_static_method(
                services_class,
                "getFusedLocationProviderClient",
                "(Landroid/content/Context;)Lcom/google/android/gms/location/FusedLocationProviderClient;",
                &[JValue::Object(context)],
            )
            .map_err(|e| format!("getFusedLocationProviderClient: {e}"))?
            .l()
            .map_err(|e| format!("unwrap client: {e}"))?;

        let client_global = env
            .new_global_ref(client)
            .map_err(|e| format!("new_global_ref client: {e}"))?;
        self.client = Some(client_global);

        // 2. 创建 LocationRequest（1Hz 高精度）
        let request = build_location_request(env, interval_ms)?;

        // 3. 创建 Kotlin LocationCallback shim 实例
        let callback_class = env
            .find_class("com/ferrisnav/location/RustLocationCallback")
            .map_err(|e| format!("find RustLocationCallback: {e}"))?;

        let callback = env
            .new_object(callback_class, "()V", &[])
            .map_err(|e| format!("new RustLocationCallback: {e}"))?;

        // 4. requestLocationUpdates(request, callback, looper)
        let looper_class = env
            .find_class("android/os/Looper")
            .map_err(|e| format!("find Looper: {e}"))?;

        let looper = env
            .call_static_method(
                looper_class,
                "getMainLooper",
                "()Landroid/os/Looper;",
                &[],
            )
            .map_err(|e| format!("getMainLooper: {e}"))?
            .l()
            .map_err(|e| format!("unwrap looper: {e}"))?;

        env.call_method(
            self.client.as_ref().unwrap().as_obj(),
            "requestLocationUpdates",
            "(Lcom/google/android/gms/location/LocationRequest;Lcom/google/android/gms/location/LocationCallback;Landroid/os/Looper;)Lcom/google/android/gms/location/Task;",
            &[
                JValue::Object(&request),
                JValue::Object(&callback),
                JValue::Object(&looper),
            ],
        )
        .map_err(|e| format!("requestLocationUpdates: {e}"))?;

        // 3. 保存全局引用（requestLocationUpdates 之后，避免所有权冲突）
        let callback_global = env
            .new_global_ref(callback)
            .map_err(|e| format!("new_global_ref callback: {e}"))?;
        self.callback = Some(callback_global.clone());

        self.started = true;
        Ok(())
    }

    /// 停止定位更新。
    pub fn stop(&mut self, env: &mut JNIEnv) -> Result<(), String> {
        if !self.started {
            return Ok(());
        }

        if let Some(callback) = &self.callback {
            env.call_method(
                self.client.as_ref().unwrap().as_obj(),
                "removeLocationUpdates",
                "(Lcom/google/android/gms/location/LocationCallback;)V",
                &[JValue::Object(callback.as_obj())],
            )
            .map_err(|e| format!("removeLocationUpdates: {e}"))?;
        }

        self.started = false;
        self.callback = None;
        Ok(())
    }

    /// 接收最近一次定位（供 Kotlin shim 调用）。
    pub fn on_location(&mut self, lat: f64, lon: f64, speed: f32, accuracy: f32) {
        self.last_location = Some((lat, lon, speed, accuracy));
    }

    /// 获取最近一次定位。
    pub fn last_location(&self) -> Option<(f64, f64, f32, f32)> {
        self.last_location
    }
}

/// 构建 LocationRequest.Builder(Priority.PRIORITY_HIGH_ACCURACY, intervalMs).build()
fn build_location_request(env: &mut JNIEnv, interval_ms: jlong) -> Result<JObject<'static>, String> {
    let builder_class = env
        .find_class("com/google/android/gms/location/LocationRequest$Builder")
        .map_err(|e| format!("find LocationRequest$Builder: {e}"))?;

    // Priority.PRIORITY_HIGH_ACCURACY = 100
    // P0-10：LocationRequest.Builder 构造函数是 (long priority, long intervalMillis)，
    // JNI 签名必须为 (JJ)V，与传入的两个 JValue::Long 匹配。
    let builder = env
        .new_object(
            builder_class,
            "(JJ)V",
            &[JValue::Long(100), JValue::Long(interval_ms)],
        )
        .map_err(|e| format!("new Builder: {e}"))?;

    let request = env
        .call_method(
            builder,
            "build",
            "()Lcom/google/android/gms/location/LocationRequest;",
            &[],
        )
        .map_err(|e| format!("Builder.build: {e}"))?
        .l()
        .map_err(|e| format!("unwrap request: {e}"))?;

    // 泄漏为 'static（GlobalRef 更安全，但简化处理）
    Ok(unsafe { std::mem::transmute(request) })
}

// ---------------------------------------------------------------------------
// JNI 入口：被 Kotlin RustLocationCallback.shim 调用
// ---------------------------------------------------------------------------

static GMS_CLIENT: Mutex<Option<GmsLocationClient>> = Mutex::new(None);

fn client() -> std::sync::MutexGuard<'static, Option<GmsLocationClient>> {
    let mut g = GMS_CLIENT.lock().unwrap();
    if g.is_none() {
        *g = Some(GmsLocationClient::new());
    }
    g
}

/// Kotlin shim 回调：定位结果到达
#[no_mangle]
pub extern "C" fn Java_com_ferrisnav_location_RustLocationCallback_nativeOnLocationResult(
    _env: JNIEnv,
    _class: JClass,
    lat: jdouble,
    lon: jdouble,
    speed: jfloat,
    accuracy: jfloat,
) {
    if let Some(c) = client().as_mut() {
        c.on_location(lat, lon, speed, accuracy);
    }
    // 直接喂给 MobileEngine::tick
    crate::mobile::ENGINE
        .get()
        .map(|m| {
            let mut e = m.lock().unwrap();
            e.tick(lat, lon, speed as f64);
        });
}

/// Kotlin 侧调用：启动定位（由 Service.onStartCommand 触发）
#[no_mangle]
pub extern "C" fn Java_com_ferrisnav_service_RustNavigationService_nativeStart(
    mut env: JNIEnv,
    _class: JClass,
    context: JObject,
    interval_ms: jlong,
) -> jint {
    match client().as_mut().unwrap().start(&mut env, &context, interval_ms) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("GMS start error: {e}");
            1
        }
    }
}

/// Kotlin 侧调用：停止定位
#[no_mangle]
pub extern "C" fn Java_com_ferrisnav_service_RustNavigationService_nativeStop(
    mut env: JNIEnv,
    _class: JClass,
) -> jint {
    match client().as_mut().unwrap().stop(&mut env) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("GMS stop error: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    // Android-only 模块，桌面端无法测试 JNI 逻辑。
    // 契约测试在 mobile.rs::tests 中覆盖。
}
