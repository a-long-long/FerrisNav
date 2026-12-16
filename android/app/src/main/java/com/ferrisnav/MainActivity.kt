package com.ferrisnav

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import com.ferrisnav.service.RustNavigationService

/**
 * 主 Activity：处理定位权限请求，发起导航服务。
 *
 * 权限流程：
 * 1. ACCESS_FINE_LOCATION（前台精确位置）
 * 2. ACCESS_BACKGROUND_LOCATION（后台位置，Android 10+）
 * 3. POST_NOTIFICATIONS（通知，Android 13+）
 */
class MainActivity : AppCompatActivity() {

    companion object {
        private const val REQUEST_LOCATION = 1001
        private const val REQUEST_BACKGROUND_LOCATION = 1002
        private const val REQUEST_NOTIFICATIONS = 1003
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        ensureLocationPermissions()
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
