# FerrisNav 资源许可与署名

FerrisNav 只使用 OsmAnd 官方地图格式与官方资源，不引入自有不兼容格式。随包只带世界底图与基础资源，其余地图和资源在 App 内下载。

## 地图数据

- 地图数据来自 OpenStreetMap，经 OsmAnd 官方工具生成 OBF。
- 署名：© OpenStreetMap contributors
- 许可：Open Database License（ODbL），详见 https://www.openstreetmap.org/copyright
- 官方下载源：https://download.osmand.net/

## OsmAnd 代码与资源

- OsmAnd 项目：https://github.com/osmandapp/OsmAnd
- 主体代码与多数资源：GPL-3.0；详见 OsmAnd 仓库 `LICENSE` 与 `AUTHORS`。
- 默认渲染样式主要贡献者：Hardy Mueller；Leonid Barsukov（xmd5a，Topo / LightRS / UniRS）。

## 图标

- OpenSVGMap Icons：公共领域贡献，详见 `icons/LICENSE.Open-SVG-Map-Icons.txt`。
- Icons8 图标：专有许可，仅按 OsmAnd 资源中的授权使用，详见 `icons/LICENSE.icons8.txt`。
- Flat Icons / Flaticon 图标：CC BY 3.0，详见 OsmAnd 资源仓库 `LICENSE`。

## 字体

- 随包字体 Roboto / DroidSansFallback：Apache License 2.0，详见 `rendering_styles/fonts/LICENSE.txt`。

## 语音与其他下载资源

- FerrisNav 不随包完整语音包；用户在 App 内下载的官方语音包、地形、wiki、travel、depth 等扩展资源沿用各自许可与署名要求。
- 世界底图 `World_basemap.obf` 是官方 OBF，由打包流程从官方地图目录暂存，不入库；发布包中必须保留本署名文件。
