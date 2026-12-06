// PBF 导入入口：保留 PBF→OBF 转换的钩子（对齐 nav-desktop 的 ObfBuilder）。
// 主数据路径已切换为 OBF（见 obf.rs），本模块仅保留占位以便后续接入 OsmAnd-tools。

pub use crate::map::obf::ObfFile;

/// 从 PBF 路径导入：当前版本提示需用 OsmAnd Map Creator 生成 OBF。
pub fn import_hint(pbf_path: &str) -> String {
    format!("PBF 导入待接入 OsmAnd-tools: {}", pbf_path)
}
