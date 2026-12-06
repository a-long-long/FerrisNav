// MBTiles 瓦片容器（只读 SQLite）：解析 metadata 表与 tiles 表，提供 XYZ → tile_data 查询。
// 规范：tile_row 从底部算（TMS），故 XYZ y 需翻转为 2^z-1-y；兼容直接以 XYZ y 存行的实现。

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Mbtiles {
    pub path: PathBuf,
    pub name: String,
    pub format: String,
    pub min_z: u8,
    pub max_z: u8,
    pub bounds: Option<(f64, f64, f64, f64)>, // west, south, east, north
    pub tile_count: i64,
    pub scheme: String,  // "tms"（规范）或 metadata 显式声明的 "xyz"
    conn: Connection,
}

impl Mbtiles {
    /// 打开只读 MBTiles 文件并读取 metadata / tiles 结构
    pub fn open(path: &str) -> Result<Self, String> {
        let p = Path::new(path);
        if !p.is_file() { return Err(format!("文件不存在: {}", path)); }
        let conn = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("打开 SQLite 失败: {}", e))?;
        let has_tiles: Option<i32> = conn.query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='tiles'",
            [], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if has_tiles.is_none() { return Err("不是有效的 MBTiles（缺少 tiles 表）".into()); }

        let mut meta = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT name, value FROM metadata")
                .map_err(|e| format!("读取 metadata 失败: {}", e))?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            }).map_err(|e| e.to_string())?;
            for row in rows {
                let (k, v) = row.map_err(|e| e.to_string())?;
                if let Some(v) = v { meta.insert(k, v); }
            }
        }
        let name = meta.get("name").cloned()
            .or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "MBTiles".into());
        let format = meta.get("format").cloned().unwrap_or_else(|| "png".into());
        let min_z = meta.get("minzoom").and_then(|s| s.parse().ok()).unwrap_or(0);
        let max_z = meta.get("maxzoom").and_then(|s| s.parse().ok()).unwrap_or(22);
        let bounds = meta.get("bounds").and_then(|s| {
            let v: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == 4 { Some((v[0], v[1], v[2], v[3])) } else { None }
        });
        let tile_count: i64 = conn.query_row("SELECT count(*) FROM tiles", [], |r| r.get(0))
            .unwrap_or(0);
        let scheme = meta.get("scheme").cloned().unwrap_or_else(|| "tms".into());

        Ok(Self {
            path: p.to_path_buf(), name, format, min_z, max_z, bounds, tile_count, scheme, conn,
        })
    }

    /// 按 XYZ 坐标取瓦片字节。规范 MBTiles 的 tile_row 自底部算（TMS），
    /// 仅当 metadata 显式声明 scheme=xyz 时直接用 y。
    pub fn tile(&self, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        if z > 31 || u64::from(y) >= (1u64 << z) { return None; }
        let row = if self.scheme.eq_ignore_ascii_case("xyz") {
            y as i64
        } else {
            ((1u64 << z) - 1 - y as u64) as i64
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT tile_data FROM tiles WHERE zoom_level=?1 AND tile_column=?2 AND tile_row=?3 LIMIT 1"
        ).ok()?;
        stmt.query_row(params![z as i64, x as i64, row], |r| r.get::<_, Vec<u8>>(0))
            .optional().ok().flatten()
    }

    /// 是否支持当前渲染管线（PNG/JPG/WebP 可由 image 解码；PBF 矢量瓦片暂不支持）
    pub fn raster_supported(&self) -> bool {
        matches!(self.format.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("ferrisnav-mbtiles-{}-{}.mbtiles", name, std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    fn create_db(path: &Path, tms_rows: bool) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB,
                                 PRIMARY KEY (zoom_level, tile_column, tile_row));"
        ).unwrap();
        for (k, v) in [
            ("name", "测试地图"), ("format", "png"), ("minzoom", "1"),
            ("maxzoom", "3"), ("bounds", "-180,-85,180,85"),
        ] {
            conn.execute("INSERT INTO metadata (name,value) VALUES (?1,?2)", params![k, v]).unwrap();
        }
        // z=1,y=0 → TMS row=1；显式 xyz 方案时 row=0
        let row = if tms_rows {
            1i64
        } else {
            conn.execute("INSERT INTO metadata (name,value) VALUES ('scheme','xyz')", [])
                .unwrap();
            0i64
        };
        conn.execute(
            "INSERT INTO tiles (zoom_level,tile_column,tile_row,tile_data) VALUES (1,1,?1,?2)",
            params![row, vec![0x89u8, b'P', b'N', b'G']],
        ).unwrap();
    }

    #[test]
    fn opens_metadata_and_reads_tms_tile() {
        let p = temp_db("tms");
        create_db(&p, true);
        let mb = Mbtiles::open(p.to_str().unwrap()).unwrap();
        assert_eq!(mb.name, "测试地图");
        assert_eq!(mb.format, "png");
        assert_eq!((mb.min_z, mb.max_z), (1, 3));
        assert_eq!(mb.bounds, Some((-180.0, -85.0, 180.0, 85.0)));
        assert_eq!(mb.tile_count, 1);
        assert_eq!(mb.tile(1, 1, 0), Some(vec![0x89, b'P', b'N', b'G']));
        assert_eq!(mb.tile(1, 1, 1), None);
        assert!(mb.raster_supported());
        drop(mb);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn honors_explicit_xyz_scheme() {
        let p = temp_db("xyz");
        create_db(&p, false);
        let mb = Mbtiles::open(p.to_str().unwrap()).unwrap();
        assert_eq!(mb.tile(1, 1, 0), Some(vec![0x89, b'P', b'N', b'G']));
        drop(mb);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn rejects_missing_file_and_non_database() {
        assert!(Mbtiles::open("E:/definitely-not-exists.mbtiles").is_err());
        let p = temp_db("bad");
        std::fs::write(&p, b"not a sqlite file").unwrap();
        assert!(Mbtiles::open(p.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(&p);
    }
}
