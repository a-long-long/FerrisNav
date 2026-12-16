package com.ferrisnav.location

import android.location.Location
import com.google.android.gms.location.LocationCallback
import com.google.android.gms.location.LocationResult

/**
 * Kotlin 最小壳：Rust JNI 定位回调 shim。
 *
 * 唯一职责：把 GMS LocationResult 转成原始字段，调回 Rust native 方法。
 * 定位请求、FusedLocationProvider 实例、回调注册全部在 Rust 侧完成。
 */
class RustLocationCallback : LocationCallback() {

    external fun nativeOnLocationResult(
        lat: Double,
        lon: Double,
        speed: Float,
        accuracy: Float
    )

    override fun onLocationResult(result: LocationResult) {
        val loc: Location = result.lastLocation ?: return
        nativeOnLocationResult(
            loc.latitude,
            loc.longitude,
            loc.speed,
            loc.accuracy
        )
    }
}
