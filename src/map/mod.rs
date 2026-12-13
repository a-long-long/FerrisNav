// 地图模块：OBF 读取 + 矢量渲染
// 数据格式与 nav-desktop 一致：OsmAnd .obf（不依赖 Java 引擎）

pub mod fit;
pub mod mbtiles;
pub mod measure;
pub mod obf;
pub mod obf_address;
pub mod obf_nameindex;
pub mod obf_poi;
pub mod obf_routing;
pub mod obf_transport;
pub mod pbf;
pub mod along;
pub mod geocoder;
pub mod layers;
pub mod perspective;
pub mod depth;
pub mod feature_card;
pub mod region_tree;
pub mod style_engine;
pub mod svg_icons;
pub mod terrain;
pub mod terrain_export;
pub mod tiles;
pub mod apply_if;
pub mod text;
pub mod simplify;

pub use obf::{MapObject, ObfFile};
pub use obf_address::{AddressEntry, AddressIndex, AddrKind};
pub use obf_nameindex::{NameIndex, NameIndexEntry};
pub use obf_poi::{Poi, PoiIndex};
pub use obf_routing::{RouteDataObject, RoutingIndex};
pub use obf_transport::{IncompleteRoute, MergedRoute, TransitIndex, TransitRoute, TransitStop};
