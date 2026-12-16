package com.ferrisnav.api

import android.app.Service
import android.content.Intent
import android.os.IBinder
import android.os.RemoteCallbackList
import android.util.Log
import com.ferrisnav.MobileEngine
import com.ferrisnav.service.RustNavigationService

/**
 * AIDL 外部 API 服务。
 *
 * 外部应用通过 bindService() 绑定此服务，调用 FerrisNav 的导航/搜索能力。
 * 与 RustNavigationService（前台服务）解耦——此服务只做 IPC 桥接，
 * 实际导航生命周期由 RustNavigationService 管理。
 *
 * 权限：exported=true，任何应用可绑定。
 * 安全模型：只读导航状态 + 受控的导航启动。
 */
class FerrisNavAidlService : Service() {

    companion object {
        private const val TAG = "FerrisNavAidl"

        init {
            System.loadLibrary("ferrisnav")
        }
    }

    private val callbacks = RemoteCallbackList<INavigationCallback>()
    private lateinit var engine: MobileEngine

    override fun onCreate() {
        super.onCreate()
        engine = MobileEngine()
        engine.init()
        Log.i(TAG, "AIDL Service created")
    }

    override fun onBind(intent: Intent?): IBinder {
        Log.i(TAG, "bindService: ${intent?.action}")
        return binder
    }

    private val binder = object : IFerrisNavAidl.Stub() {

        override fun startNavigation(obfPath: String?, toLat: Double, toLon: Double): Int {
            if (obfPath.isNullOrEmpty()) return 1
            // 委托给前台导航服务
            val svcIntent = Intent(this@FerrisNavAidlService, RustNavigationService::class.java).apply {
                action = RustNavigationService.ACTION_START
                putExtra(RustNavigationService.EXTRA_OBF_PATH, obfPath)
                putExtra(RustNavigationService.EXTRA_TO_LAT, toLat)
                putExtra(RustNavigationService.EXTRA_TO_LON, toLon)
            }
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                startForegroundService(svcIntent)
            } else {
                startService(svcIntent)
            }
            return 0
        }

        override fun stopNavigation(): Int {
            val svcIntent = Intent(this@FerrisNavAidlService, RustNavigationService::class.java).apply {
                action = RustNavigationService.ACTION_STOP
            }
            startService(svcIntent)
            return 0
        }

        override fun isNavigating(): Boolean {
            // 简化：通过 state JSON 判断
            val json = engine.stateJson() ?: return false
            return json.contains("\"has_route\":true")
        }

        override fun search(query: String?, limit: Int): String? {
            if (query.isNullOrEmpty()) return "[]"
            return engine.search(query, limit)
        }

        override fun getStateJson(): String? {
            return engine.stateJson()
        }

        override fun pollVoice(): String? {
            return engine.pollVoice()
        }

        override fun registerNavigationCallback(callback: INavigationCallback?) {
            if (callback != null) {
                callbacks.register(callback)
            }
        }

        override fun unregisterNavigationCallback(callback: INavigationCallback?) {
            if (callback != null) {
                callbacks.unregister(callback)
            }
        }
    }

    override fun onDestroy() {
        callbacks.kill()
        super.onDestroy()
        Log.i(TAG, "AIDL Service destroyed")
    }
}