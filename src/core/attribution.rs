// 资源许可注册表：结构化管理随包与下载扩展资源的署名/许可
// 对齐 res/ATTRIBUTION.md，供 UI 设置页逐项展示

/// 资源许可条目
#[derive(Clone, Debug, PartialEq)]
pub struct LicenseEntry {
    pub name: &'static str,
    pub source: &'static str,
    pub license: &'static str,
    pub attribution: &'static str,
    /// 是否随包（false = 用户在 App 内下载的扩展资源）
    pub bundled: bool,
    /// 许可详情 URL
    pub url: &'static str,
}

/// 随包资源许可（启动即生效）
pub static BUNDLED_LICENSES: &[LicenseEntry] = &[
    LicenseEntry {
        name: "世界底图 World_basemap.obf",
        source: "OpenStreetMap contributors",
        license: "ODbL (Open Database License)",
        attribution: "© OpenStreetMap contributors",
        bundled: true,
        url: "https://www.openstreetmap.org/copyright",
    },
    LicenseEntry {
        name: "OsmAnd 代码与资源",
        source: "osmandapp/OsmAnd",
        license: "GPL-3.0",
        attribution: "OsmAnd Contributors",
        bundled: true,
        url: "https://github.com/osmandapp/OsmAnd/blob/master/LICENSE",
    },
    LicenseEntry {
        name: "OpenSVGMap Icons",
        source: "OpenSVGMap",
        license: "Public Domain",
        attribution: "OpenSVGMap Contributors",
        bundled: true,
        url: "https://github.com/opensvgmap/opensvgmap",
    },
    LicenseEntry {
        name: "Icons8 Icons",
        source: "Icons8",
        license: "Icons8 Free License",
        attribution: "© Icons8 LLC",
        bundled: true,
        url: "https://icons8.com/",
    },
    LicenseEntry {
        name: "Roboto 字体",
        source: "Google",
        license: "Apache License 2.0",
        attribution: "© Google Inc.",
        bundled: true,
        url: "https://www.apache.org/licenses/LICENSE-2.0",
    },
    LicenseEntry {
        name: "DroidSansFallback 字体",
        source: "Android Open Source Project",
        license: "Apache License 2.0",
        attribution: "© Google Inc.",
        bundled: true,
        url: "https://www.apache.org/licenses/LICENSE-2.0",
    },
];

/// 用户下载的扩展资源许可（按需查询）
pub static EXTENDED_LICENSES: &[LicenseEntry] = &[
    LicenseEntry {
        name: "区域 OBF 地图（中国/欧洲/北美等）",
        source: "OpenStreetMap via download.osmand.net",
        license: "ODbL",
        attribution: "© OpenStreetMap contributors",
        bundled: false,
        url: "https://download.osmand.net/",
    },
    LicenseEntry {
        name: "地形等高线（SRTM 插件）",
        source: "NASA SRTM / viewfinderpanoramas",
        license: "Public Domain (NASA)",
        attribution: "NASA JPL",
        bundled: false,
        url: "https://www2.jpl.nasa.gov/srtm/",
    },
    LicenseEntry {
        name: "维基百科（Wiki 插件）",
        source: "Wikipedia",
        license: "CC BY-SA 4.0",
        attribution: "© Wikipedia contributors",
        bundled: false,
        url: "https://creativecommons.org/licenses/by-sa/4.0/",
    },
    LicenseEntry {
        name: "旅游指南（Travel 插件）",
        source: "Wikivoyage",
        license: "CC BY-SA 4.0",
        attribution: "© Wikivoyage contributors",
        bundled: false,
        url: "https://creativecommons.org/licenses/by-sa/4.0/",
    },
    LicenseEntry {
        name: "Piper 中文语音模型",
        source: "rhasspy/piper-voices",
        license: "MIT (model: CC BY-NC-SA)",
        attribution: "© Rhasspy",
        bundled: false,
        url: "https://github.com/rhasspy/piper",
    },
    LicenseEntry {
        name: "海洋深度（Depth 插件）",
        source: "ETOPO1 / GEBCO",
        license: "Public Domain",
        attribution: "NOAA / GEBCO",
        bundled: false,
        url: "https://www.gebco.net/",
    },
];

/// 列出所有许可（供 UI 设置页）
pub fn list_all() -> Vec<&'static LicenseEntry> {
    BUNDLED_LICENSES.iter().chain(EXTENDED_LICENSES.iter()).collect()
}

/// 只列出随包资源
pub fn list_bundled() -> &'static [LicenseEntry] { BUNDLED_LICENSES }

/// 只列出下载扩展资源
pub fn list_extended() -> &'static [LicenseEntry] { EXTENDED_LICENSES }

/// 生成纯文本署名页（可写入 UI 或导出文件）
pub fn attribution_text() -> String {
    let mut out = String::new();
    out.push_str("=== FerrisNav 资源署名 ===\n\n");
    out.push_str("【随包资源】\n");
    for e in BUNDLED_LICENSES {
        out.push_str(&format!("• {} — {}\n  许可：{}\n  {}\n\n", e.name, e.attribution, e.license, e.url));
    }
    out.push_str("【下载扩展资源】\n");
    for e in EXTENDED_LICENSES {
        out.push_str(&format!("• {} — {}\n  许可：{}\n  {}\n\n", e.name, e.attribution, e.license, e.url));
    }
    out
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_required_entries() {
        // ODbL 必须有
        assert!(list_all().iter().any(|e| e.license.contains("ODbL")));
        // GPL 必须有
        assert!(list_all().iter().any(|e| e.license.contains("GPL-3.0")));
        // CC BY-SA 必须有（wiki/travel）
        assert!(list_all().iter().any(|e| e.license.contains("CC BY-SA")));
    }

    #[test]
    fn bundled_flag_consistency() {
        for e in BUNDLED_LICENSES {
            assert!(e.bundled, "{} 应标记为随包", e.name);
        }
        for e in EXTENDED_LICENSES {
            assert!(!e.bundled, "{} 应标记为扩展", e.name);
        }
    }

    #[test]
    fn attribution_text_contains_all_sources() {
        let text = attribution_text();
        assert!(text.contains("OpenStreetMap"));
        assert!(text.contains("OsmAnd"));
        assert!(text.contains("随包资源"));
        assert!(text.contains("下载扩展资源"));
    }

    #[test]
    fn entries_have_required_fields() {
        for e in list_all() {
            assert!(!e.name.is_empty());
            assert!(!e.license.is_empty());
            assert!(!e.attribution.is_empty());
            assert!(e.url.starts_with("https://"), "{} URL 应是 https", e.name);
        }
    }
}
