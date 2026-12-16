package com.ferrisnav

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import com.ferrisnav.service.RustNavigationService

/**
 * 主 Activity：处理定位权限请求 + geo: 外部唤起。
 *
 * 权限流程：
 * 1. ACCESS_FINE_LOCATION（前台精确位置）
 * 2. ACCESS_BACKGROUND_LOCATION（后台位置，Android 10+）
 * 3. POST_NOTIFICATIONS（通知，Android 13+）
 *
 * geo: 外部唤起：
 * - geo:39.9087,116.3975          → 定位到坐标
 * - geo:39.9087,116.3975?q=天安门  → 定位到坐标并搜索
 * - geo:0,0?q=上海外滩             → 纯搜索
 * - google.navigation:q=天安门    → 直接导航
 */
class MainActivity : AppCompatActivity() {

    companion object {
        private const val TAG = "FerrisNavMain"
        private const val REQUEST_LOCATION = 1001
        private const val REQUEST_BACKGROUND_LOCATION = 1002
        private const val REQUEST_NOTIFICATIONS = 1003
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        handleIntent(intent)
        ensureLocationPermissions()
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    /** 处理外部唤起 Intent（geo: / google.navigation:） */
    private fun handleIntent(intent: Intent?) {
        val data: Uri = intent?.data ?: return
        val scheme = data.scheme ?: return

        when (scheme) {
            "geo" -> handleGeoUri(data)
            "google.navigation" -> handleGoogleNavigation(data)
            else -> Log.w(TAG, "Unknown scheme: $scheme")
        }
    }

    /** geo: URI 处理 */
    private fun handleGeoUri(uri: Uri) {
        // 交给 Rust 解析（复用 fnav_parse_geo）
        // 这里先在 Kotlin 侧做基础解析，后续通过 AIDL 传给 Rust 引擎
        val query = uri.getQueryParameter("q")
        val parts = uri.schemeSpecificPart.split('?').firstOrNull() ?: ""
        val coords = parts.split(',')

        when {
            // geo:lat,lon
            coords.size == 2 && coords[0].toDoubleOrNull() != null -> {
                val lat = coords[0].toDouble()
                val lon = coords[1].toDouble()
                Log.i(TAG, "geo: coords=($lat, $lon) q=$query")
                Toast.makeText(this, "坐标: $lat, $lon", Toast.LENGTH_SHORT).show()
                // TODO: 加载地图并定位到该坐标
            }
            // geo:0,0?q=... 纯搜索
            !query.isNullOrEmpty() && coords.firstOrNull() == "0" -> {
                Log.i(TAG, "geo: query=$query")
                Toast.makeText(this, "搜索: $query", Toast.LENGTH_SHORT).show()
                // TODO: 调用 search AIDL
            }
            else -> Log.w(TAG, "Unrecognized geo URI: $uri")
        }
    }

    /** google.navigation: URI 处理（直接导航） */
    private fun handleGoogleNavigation(uri: Uri) {
        val query = uri.getQueryParameter("q")
        Log.i(TAG, "google.navigation: q=$query")
        // google.navigation:q=lat,lon 或 q=地址文本
        // 解析经纬度或搜索
        Toast.makeText(this, "导航到: $query", Toast.LENGTH_SHORT).show()
        // TODO: 解析目的地并启动导航
    }

    private fun ensureLocationPermissions() {
        if (ActivityCompat.checkSelfPermission(
                this, Manifest.permission.ACCESS_FINE_LOCATION
            ) != PackageManager.PERMISSION_GRANTED
        ) {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.ACCESS_FINE_LOCATION),
                REQUEST_LOCATION
            )
        } else {
            ensureBackgroundLocation()
        }
    }

    private fun ensureBackgroundLocation() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            ActivityCompat.checkSelfPermission(
                this, Manifest.permission.ACCESS_BACKGROUND_LOCATION
            ) != PackageManager.PERMISSION_GRANTED
        ) {
            // 引导用户设置「始终允许」
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.ACCESS_BACKGROUND_LOCATION),
                REQUEST_BACKGROUND_LOCATION
            )
        } else {
            ensureNotifications()
        }
    }

    private fun ensureNotifications() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ActivityCompat.checkSelfPermission(
                this, Manifest.permission.POST_NOTIFICATIONS
            ) != PackageManager.PERMISSION_GRANTED
        ) {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                REQUEST_NOTIFICATIONS
            )
        } else {
            onPermissionsReady()
        }
    }

    private fun onPermissionsReady() {
        // 权限就绪，可发起导航
        Toast.makeText(this, "权限就绪，可开始导航", Toast.LENGTH_SHORT).show()
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        when (requestCode) {
            REQUEST_LOCATION -> {
                if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
                    ensureBackgroundLocation()
                } else {
                    Toast.makeText(this, "需要定位权限才能导航", Toast.LENGTH_LONG).show()
                }
            }
            REQUEST_BACKGROUND_LOCATION -> ensureNotifications()
            REQUEST_NOTIFICATIONS -> onPermissionsReady()
        }
    }

    /** 由 UI 按钮调用：启动导航服务 */
    fun startNavigation(obfPath: String, toLat: Double, toLon: Double) {
        val intent = Intent(this, RustNavigationService::class.java).apply {
            action = RustNavigationService.ACTION_START
            putExtra(RustNavigationService.EXTRA_OBF_PATH, obfPath)
            putExtra(RustNavigationService.EXTRA_TO_LAT, toLat)
            putExtra(RustNavigationService.EXTRA_TO_LON, toLon)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            startForegroundService(intent)
        } else {
            startService(intent)
        }
    }

    /** 由 UI 按钮调用：停止导航服务 */
    fun stopNavigation() {
        val intent = Intent(this, RustNavigationService::class.java).apply {
            action = RustNavigationService.ACTION_STOP
        }
        startService(intent)
    }
}
