// 地图 PNG 导出：对齐 nav-desktop NavIOMgr.exportMapPng。
// 优先按应用窗口矩形裁剪（只导出地图窗口而非整屏），回退全屏快照。
// Windows 用 PowerShell System.Drawing；Linux 用 ImageMagick import。

use std::path::Path;
use std::process::Command;

/// 导出应用窗口（若找到）到 PNG；找不到窗口时回退全屏
pub fn export_png(path: &str) -> Result<(), String> { export_png_with_title(path, "FerrisNav") }

/// 指定窗口标题关键字的导出（测试/多窗口场景）
pub fn export_png_with_title(path: &str, title_key: &str) -> Result<(), String> {
    if path.trim().is_empty() { return Err("导出路径为空".into()); }
    if let Some(p) = Path::new(path).parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p).map_err(|e| format!("创建目录失败: {}", e))?;
        }
    }
    #[cfg(windows)]
    {
        let safe = path.replace('\'', "''");
        let key = title_key.replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Drawing; Add-Type -AssemblyName System.Windows.Forms; \
             Add-Type @'\nusing System;using System.Runtime.InteropServices;using System.Text;\
             public class W {{[DllImport(\"user32.dll\")]public static extern IntPtr GetForegroundWindow();\
             [DllImport(\"user32.dll\")]public static extern bool GetWindowRect(IntPtr h,out R r);\
             [StructLayout(LayoutKind.Sequential)]public struct R{{public int L,T,Rr,B;}}}}\n'@; \
             $bmp=$null;\
             foreach($p in (Get-Process | Where-Object {{$_.MainWindowTitle -like '*{key}*'}})){{\
               $r=New-Object W+R; [void][W]::GetWindowRect($p.MainWindowHandle,[ref]$r);\
               $w=$r.Rr-$r.L; $h=$r.B-$r.T; if($w -gt 100 -and $h -gt 100){{\
                 $bmp=New-Object System.Drawing.Bitmap($w,$h);\
                 $g=[System.Drawing.Graphics]::FromImage($bmp);\
                 $g.CopyFromScreen($r.L,$r.T,0,0,$bmp.Size); $g.Dispose(); break;}}}};\
             if($bmp -eq $null){{\
               $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds;\
               $bmp=New-Object System.Drawing.Bitmap($b.Width,$b.Height);\
               $g=[System.Drawing.Graphics]::FromImage($bmp);\
               $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $g.Dispose()}};\
             $bmp.Save('{safe}',[System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()",
            safe = safe, key = key,
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output().map_err(|e| format!("调用截图失败: {}", e))?;
        if !out.status.success() {
            return Err(format!("截图失败: {}", String::from_utf8_lossy(&out.stderr)));
        }
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("import")
            .args(["-window", "root", path])
            .output().map_err(|e| format!("调用 import 失败（需 ImageMagick）: {}", e))?;
        if !out.status.success() {
            return Err(format!("截图失败: {}", String::from_utf8_lossy(&out.stderr)));
        }
    }
    if !Path::new(path).is_file() { return Err("截图文件未生成".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_path() {
        #[cfg(windows)] assert!(export_png("").is_err());
    }
}
