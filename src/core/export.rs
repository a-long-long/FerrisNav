// 地图 PNG 导出：对齐 nav-desktop NavIOMgr.exportMapPng（全屏快照版）。
// Windows 用 PowerShell System.Drawing.CopyFromScreen；Linux 用 ImageMagick import。
// 跨进程截图常用于事后比对，仅导出到用户指定路径，不修改项目文件。

use std::path::Path;
use std::process::Command;

pub fn export_png(path: &str) -> Result<(), String> {
    if path.trim().is_empty() { return Err("导出路径为空".into()); }
    if let Some(p) = Path::new(path).parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p).map_err(|e| format!("创建目录失败: {}", e))?;
        }
    }
    #[cfg(windows)]
    {
        let safe = path.replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Drawing; Add-Type -AssemblyName System.Windows.Forms; \
             $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
             $bmp=New-Object System.Drawing.Bitmap($b.Width,$b.Height); \
             $g=[System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); \
             $bmp.Save('{}',[System.Drawing.Imaging.ImageFormat]::Png); \
             $g.Dispose(); $bmp.Dispose()",
            safe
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
