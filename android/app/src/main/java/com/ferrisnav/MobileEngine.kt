package com.ferrisnav

/**
 * Rust C ABI 的 Kotlin 绑定。
 *
 * JNI 桥接代码在 mobile/android-jni.c，编译为 libferrisnav.so。
 * 所有方法对应 fnav_* C 函数。
 */
class MobileEngine {

    external fun init(): Int
    external fun shutdown(): Int
    external fun loadObf(path: String): Int
    external fun search(query: String, limit: Int): String?
    external fun plan(fromLat: Double, fromLon: Double, toLat: Double, toLon: Double): Int
    external fun tick(lat: Double, lon: Double, speedMps: Double): Int
    external fun stateJson(): String?
    external fun pollVoice(): String?

    companion object {
        init {
            System.loadLibrary("ferrisnav")
        }
    }
}
