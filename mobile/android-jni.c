// Android JNI 桥接示例：把 C ABI 暴露给 Java/Kotlin（包名 com.ferrisnav，类 MobileEngine）
// 编译：用 NDK 将本文件与 cargo-ndk 生成的 libferrisnav.so 一起打包到 jniLibs/<abi>/
// 非 Android 目标下不参与编译（本机无 jni.h）。
#ifdef __ANDROID__
#include <jni.h>
#include "mobile.h"

JNIEXPORT jint JNICALL
Java_com_ferrisnav_MobileEngine_init(JNIEnv *env, jclass cls) {
    (void)env; (void)cls;
    return fnav_init();
}

JNIEXPORT jint JNICALL
Java_com_ferrisnav_MobileEngine_shutdown(JNIEnv *env, jclass cls) {
    (void)env; (void)cls;
    return fnav_shutdown();
}

JNIEXPORT jint JNICALL
Java_com_ferrisnav_MobileEngine_loadObf(JNIEnv *env, jclass cls, jstring path) {
    (void)cls;
    if (path == NULL) return 1;
    const char *p = (*env)->GetStringUTFChars(env, path, NULL);
    if (p == NULL) return 1;
    jint r = fnav_load_obf(p);
    (*env)->ReleaseStringUTFChars(env, path, p);
    return r;
}

JNIEXPORT jint JNICALL
Java_com_ferrisnav_MobileEngine_plan(JNIEnv *env, jclass cls,
                                     jdouble from_lat, jdouble from_lon,
                                     jdouble to_lat, jdouble to_lon) {
    (void)env; (void)cls;
    return fnav_plan(from_lat, from_lon, to_lat, to_lon);
}

JNIEXPORT jint JNICALL
Java_com_ferrisnav_MobileEngine_tick(JNIEnv *env, jclass cls,
                                     jdouble lat, jdouble lon, jdouble speed_mps) {
    (void)env; (void)cls;
    return fnav_tick(lat, lon, speed_mps);
}

static jstring to_jstring(JNIEnv *env, char *s) {
    if (s == NULL) return NULL;
    jstring r = (*env)->NewStringUTF(env, s);
    fnav_free(s);
    return r;
}

JNIEXPORT jstring JNICALL
Java_com_ferrisnav_MobileEngine_search(JNIEnv *env, jclass cls, jstring query, jint limit) {
    (void)cls;
    if (query == NULL) return NULL;
    const char *q = (*env)->GetStringUTFChars(env, query, NULL);
    if (q == NULL) return NULL;
    char *json = fnav_search(q, limit);
    (*env)->ReleaseStringUTFChars(env, query, q);
    return to_jstring(env, json);
}

JNIEXPORT jstring JNICALL
Java_com_ferrisnav_MobileEngine_stateJson(JNIEnv *env, jclass cls) {
    (void)cls;
    return to_jstring(env, fnav_state_json());
}

JNIEXPORT jstring JNICALL
Java_com_ferrisnav_MobileEngine_pollVoice(JNIEnv *env, jclass cls) {
    (void)cls;
    return to_jstring(env, fnav_poll_voice());
}

#endif /* __ANDROID__ */
