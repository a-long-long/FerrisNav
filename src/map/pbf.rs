// PBF 地图解码器
// 直接读取 .osm.pbf 文件，不做 nmbin 预编译

pub struct PbfMap {
    // TODO: PBF 数据结构
}

impl PbfMap {
    pub fn load(_path: &str) -> Result<Self, String> {
        // TODO: 实现 PBF 解码
        Ok(Self {})
    }
}
