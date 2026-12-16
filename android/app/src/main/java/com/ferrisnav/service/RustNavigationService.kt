package com.ferrisnav.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import com.ferrisnav.MainActivity
import com.ferrisnav.MobileEngine
import com.ferrisnav.R

/**
 * 前台导航服务（Kotlin 最小壳）。
 *
 * Kotlin 只做三件事：
 * 1. startForeground 通知 + WakeLock 保活（Android framework 强制）
 * 2. 调用 Rust nativeStart/nativeStop 启停定位
 * 3. 加载 .so（MobileEngine）
 *
 * 定位回调、Rust 引擎 tick、播报文案队列全部在 Rust 侧。
 */
class RustNavigationService : Service() {

    companion object {
        private const val TAG = "RustNavService"
        private const val CHANNEL_ID = "ferrisnav_navigation"
        private const val NOTIFICATION_ID = 0xB0F1

        const val ACTION_START = "com.ferrisnav.NAV_START"
        const val ACTION_STOP = "com.ferrisnav.NAV_STOP"
        const val EXTRA_OBF_PATH = "obf_path"
        const val EXTRA_TO_LAT = "to_lat"
        const val EXTRA_TO_LON = "to_lon"

        init {
            System.loadLibrary("ferrisnav")
        }
    }

    external fun nativeStart(context: Context, intervalMs: Long): Int
    external fun nativeStop(): Int

    private var wakeLock: PowerManager.WakeLock? = null
    private var notificationManager: NotificationManager? = null
    private var engine: MobileEngine? = null
    private var started = false

    override fun onCreate() {
        super.onCreate()
        notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        createChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopNavigation()
                return START_NOT_STICKY
            }
            ACTION_START -> {
                val obfPath = intent.getStringExtra(EXTRA_OBF_PATH) ?: return START_NOT_STICKY
                val toLat = intent.getDoubleExtra(EXTRA_TO_LAT, 0.0)
                val toLon = intent.getDoubleExtra(EXTRA_TO_LON, 0.0)
                startNavigation(obfPath, toLat, toLon)
            }
        }
        return START_STICKY
    }

    private fun startNavigation(obfPath: String, toLat: Double, toLon: Double) {
        if (started) return
        started = true

        // 1. 初始化 Rust 引擎并加载 OBF
        engine = MobileEngine().apply {
            init()
            val rc = loadObf(obfPath)
            if (rc != 0) {
                Log.e(TAG, "loadObf failed: $rc")
                stopSelf()
                return
            }
        }

        // 2. 通知 + WakeLock（framework 强制）
        startForeground(NOTIFICATION_ID, buildNotification("导航中…"))
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ferrisnav:nav").apply {
            setReferenceCounted(false)
            acquire(2 * 60 * 60 * 1000L)
        }

        // 3. 委托 Rust 启动 GMS 定位
        val rc = nativeStart(this, 1000L)
        if (rc != 0) {
            Log.e(TAG, "nativeStart failed: $rc")
            stopNavigation()
        }
    }

    private fun stopNavigation() {
        if (!started) return
        nativeStop()
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        engine = null
        started = false
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID, "导航服务", NotificationManager.IMPORTANCE_LOW
            ).apply { description = "FerrisNav 前台导航保活" }
            notificationManager?.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(text: String): Notification {
        val tapIntent = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopIntent = PendingIntent.getService(
            this, 1,
            Intent(this, RustNavigationService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("FerrisNav")
            .setContentText(text)
            .setSmallIcon(R.drawable.ic_action_navigation)
            .setContentIntent(tapIntent)
            .addAction(0, "停止导航", stopIntent)
            .setOngoing(true)
            .build()
    }

    override fun onDestroy() {
        stopNavigation()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
