#!/usr/bin/env python3
"""从 E:/Osmand 源码提取界面控件，生成 FerrisNav 的双形态 Slint 文件。

- Android: 解析 res/layout*/*.xml、res/menu*/*.xml、res/values*/strings.xml，
  递归展开 include，解析 @string 到简体中文（缺失回退英文）。
- nav-desktop: 扫描 src/main 下 Java 源文件中的中文 UI 字面量，
  连同已知主菜单/快捷芯片/右侧按钮文案生成桌面控件目录。

生成结果：ui/desktop.slint、ui/mobile.slint。源目录只读。
"""
from __future__ import annotations

import re
from pathlib import Path
from typing import TypedDict
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
ANDROID = Path(r"E:/Osmand/OsmAnd/OsmAnd")
DESKTOP = Path(r"E:/Osmand/nav-desktop")
OUT_DESKTOP = ROOT / "ui" / "desktop.slint"
OUT_MOBILE = ROOT / "ui" / "mobile.slint"

CJK = re.compile(r"[\u4e00-\u9fff…]")
JAVA_LITERAL = re.compile(r'"((?:\\.|[^"\\])*)"')

# include 展开时的递归栈（避免自引用循环）
_EMPTY_STACK: frozenset[Path] = frozenset()


class Node(TypedDict):
    """layout XML 里抽出的一个控件节点。"""

    kind: str
    id: str
    text: str
    tag: str
    icon: str  # @drawable/xxx 图标名（已导出为 ui/icons/*.png 时显示真实图标）
    visible: bool
    children: list["Node"]


def esc(value: str) -> str:
    return (
        value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\r", "")
        .replace("\n", "\\n")
    )


def split_tag(tag: str) -> tuple[str, str]:
    if tag.startswith("{"):
        uri, local = tag[1:].split("}", 1)
        return uri, local
    return "", tag


def local_name(tag: str) -> str:
    return split_tag(tag)[1]


def element_attrs(el: ET.Element) -> dict[str, str]:
    out: dict[str, str] = {}
    for key, value in el.attrib.items():
        uri, name = split_tag(key)
        if uri.endswith("/tools"):
            out[f"tools:{name}"] = value
        else:
            out[name] = value
    return out


def load_strings(locale: str) -> dict[str, str]:
    path = ANDROID / "res" / locale / "strings.xml"
    result: dict[str, str] = {}
    if not path.exists():
        return result
    try:
        root = ET.parse(path).getroot()
    except ET.ParseError:
        return result
    for el in root.iter():
        name = el.get("name")
        if local_name(el.tag) == "string" and name:
            text = "".join(el.itertext()).strip()
            result[name] = text
    return result


EN_STRINGS = load_strings("values")
ZH_STRINGS = load_strings("values-zh-rCN")


ID_WORDS = {
    "icon": "图标", "img": "图片", "image": "图片", "button": "按钮", "btn": "按钮",
    "edit": "输入", "text": "文本", "name": "名称", "checkbox": "复选", "check": "复选",
    "radio": "单选", "spinner": "选择", "list": "列表", "menu": "菜单", "search": "搜索",
    "arrow": "箭头", "action": "操作", "item": "项", "error": "错误", "widget": "控件",
    "direction": "方向", "secondary": "次要", "app": "应用", "version": "版本",
    "points": "点数", "count": "数量", "field": "字段", "message": "消息",
    "password": "密码", "title": "标题", "label": "标签", "primary": "主",
    "cancel": "取消", "ok": "确定", "close": "关闭", "done": "完成", "back": "返回",
    "next": "下一步", "map": "地图", "route": "路线", "nav": "导航", "file": "文件",
    "folder": "目录", "month": "月份", "reports": "报告", "view": "视图",
    "noname": "未命名",
}
KIND_LABEL = {
    "Button": "按钮", "CheckBox": "复选框", "LineEdit": "输入框",
    "ComboBox": "选择框", "Slider": "滑块",
}


def label_from_id(ident: str, tag: str = "") -> str:
    """把 XML id 回退成可读标签，避免生成 Button { text: "name_edit" } 这类占位文案。"""
    if not ident:
        return KIND_LABEL.get(tag, "控件")
    whole = ID_WORDS.get(ident.lower())
    if whole:
        return whole
    parts = [
        p for p in re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", ident).split("_") if p
    ]
    words = [ID_WORDS.get(p.lower(), p) for p in parts]
    if not words:
        return KIND_LABEL.get(tag, "控件")
    if all(CJK.match(w) for w in words):
        return "".join(words)
    return " ".join(words)


def resolve_string(name: str) -> str:
    """解析 @string/name：优先简体中文，其次英文，最后回退为可读标签。"""
    return ZH_STRINGS.get(name) or EN_STRINGS.get(name) or label_from_id(name, "Text")


def resolve_text(value: str | None, design: str | None, ident: str, tag: str = "") -> str:
    raw = value or design
    if not raw:
        return label_from_id(ident, tag)
    if raw.startswith("@string/"):
        return resolve_string(raw.split("/", 1)[1])
    if raw.startswith("@android:string/"):
        return raw.split("/", 1)[1]
    if raw.startswith("@null"):
        return label_from_id(ident, tag)
    # 源码里直接写 app_version / NoName 这类资源名时，同样转成可读标签。
    if re.fullmatch(r"[A-Za-z0-9_]+", raw):
        return label_from_id(raw, tag)
    return raw


def clean_id(raw: str) -> str:
    for prefix in ("@+id/", "@id/", "@android:id/"):
        if raw.startswith(prefix):
            return raw[len(prefix):]
    return raw.split("/")[-1] if "/" in raw else raw


def layout_index() -> dict[str, Path]:
    index: dict[str, Path] = {}
    for folder in sorted(ANDROID.glob("res/layout*")):
        if not folder.is_dir():
            continue
        for path in sorted(folder.glob("*.xml")):
            key = path.stem
            # 默认竖屏优先；其余限定符作为补充条目。
            if key not in index or folder.name == "layout":
                index[key] = path
    return index


LAYOUTS = layout_index()


def classify(tag: str, attrs: dict[str, str]) -> str:
    name = local_name(tag)
    if name in {"LinearLayout"}:
        return "hbox" if attrs.get("orientation") == "horizontal" else "vbox"
    if name in {
        "FrameLayout", "RelativeLayout", "ConstraintLayout", "CoordinatorLayout",
        "ScrollView", "NestedScrollView", "HorizontalScrollView", "MaterialCardView",
        "AppBarLayout", "Toolbar", "merge", "include",
    }:
        return "vbox"
    if name in {"TextView", "TextViewEx", "AppCompatTextView"}:
        return "Text"
    if name in {"EditText", "AppCompatEditText", "EditTextEx", "TextInputEditText"}:
        return "LineEdit"
    if name in {"Button", "AppCompatButton", "ButtonEx", "DialogButton"}:
        return "Button"
    if name in {"ImageButton", "AppCompatImageButton", "ImageView", "AppCompatImageView", "FloatingActionButton"}:
        return "Button"
    if name in {"CheckBox", "AppCompatCheckBox"}:
        return "CheckBox"
    if name in {"SwitchCompat", "SwitchMaterial"}:
        return "CheckBox"
    if name in {"RadioButton", "AppCompatRadioButton"}:
        return "CheckBox"
    if name in {"Spinner"}:
        return "ComboBox"
    if name in {"Slider", "SeekBar"}:
        return "Slider"
    if name in {"RecyclerView", "ListView", "ExpandableListView", "GridView", "ViewPager", "LockableViewPager"}:
        return "Text"
    return "vbox"


def parse_layout(path: Path, stack: frozenset[Path] = _EMPTY_STACK, depth: int = 0) -> list[Node]:
    if depth > 6 or path in stack:
        return []
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, OSError):
        return []
    return parse_element(root, stack | {path}, depth)


def parse_element(el: ET.Element, stack: frozenset[Path], depth: int) -> list[Node]:
    tag = local_name(el.tag)
    attrs = element_attrs(el)
    children = [parse_element(child, stack, depth + 1) for child in el]

    if tag == "include":
        match = re.search(r"@layout/(\w+)", attrs.get("layout", ""))
        if match and match.group(1) in LAYOUTS:
            return parse_layout(LAYOUTS[match.group(1)], stack, depth + 1)
        return []

    ident = clean_id(attrs.get("id", ""))
    kind = classify(el.tag, attrs)
    icon_raw = attrs.get("srcCompat") or attrs.get("src") or attrs.get("app:srcCompat") or ""
    icon = icon_raw.split("/")[-1] if icon_raw.startswith(("@drawable/", "@mipmap/")) else ""
    value = attrs.get("text") or attrs.get("hint") or attrs.get("contentDescription")
    design = attrs.get("tools:text")
    text = resolve_text(value, design, ident, local_name(el.tag))
    visible = attrs.get("visibility", "visible") != "gone"

    node: Node = {
        "kind": kind,
        "id": ident,
        "text": text,
        "tag": tag,
        "icon": icon,
        "visible": visible,
        "children": [child for group in children for child in group],
    }
    return [node]


def emit_node(node: Node, lines: list[str], indent: int) -> None:
    pad = " " * indent
    # gone 节点在 Android 上不参与布局，生成物里也不应作为可见控件出现。
    if not node["visible"]:
        lines.append(f"{pad}// gone: {node['tag']} {node['id']}")
        return
    kind = node["kind"]
    if kind in {"vbox", "hbox"}:
        # 没有任何子节点（或子节点全被过滤）的布局壳对界面没有贡献。
        if not node["children"]:
            return
        children: list[str] = []
        for child in node["children"]:
            emit_node(child, children, indent + 4)
        # 只有 gone 注释、没有任何真实控件的布局壳同样应该丢掉。
        if not [line for line in children if not line.strip().startswith("//")]:
            return
        layout = "VerticalLayout" if kind == "vbox" else "HorizontalLayout"
        lines.append(f"{pad}{layout} {{")
        lines.append(f"{pad}    spacing: 2px;")
        lines.extend(children)
        lines.append(f"{pad}}}")
        return

    text = esc(node["text"])
    # 没有文案也没有 id 的图片按钮，生成后只是空文案按钮，点击结果是 `已触发：`。
    if kind in {"Button", "CheckBox"} and not text.strip():
        return

    comment = f"// {node['tag']}" + (f" #{node['id']}" if node["id"] else "")
    lines.append(f"{pad}{comment}")
    icon = node.get("icon") or ""
    if icon and icon in MOBILE_ICON_NAMES:
        # 图标与控件并排保留：原来在这里提前 return，会丢掉文案和点击回调。
        lines.append(
            f'{pad}HorizontalLayout {{ spacing: 4px;'
        )
        lines.append(
            f'{pad}    Image {{ source: @image-url("icons/{icon}.png"); width: 24px; height: 24px; }}'
        )
        inner = pad + "    "
    else:
        inner = pad
    if kind == "Text":
        lines.append(f'{inner}Text {{ text: "{text}"; }}')
    elif kind == "Button":
        lines.append(f'{inner}Button {{ text: "{text}"; clicked => {{ root.control-activated("{text}"); }} }}')
    elif kind == "LineEdit":
        lines.append(
            f'{inner}LineEdit {{ text: "{text}"; '
            'accepted(value) => { root.search-submitted(value); } }'
        )
    elif kind == "CheckBox":
        lines.append(f'{inner}CheckBox {{ text: "{text}"; checked: false; toggled => {{ root.control-activated("{text}"); }} }}')
    elif kind == "ComboBox":
        lines.append(
            f'{inner}ComboBox {{ model: ["{text}"]; current-index: 0; '
            'selected(value) => { root.combo-selected(value); } }'
        )
    elif kind == "Slider":
        lines.append(
            f"{inner}Slider {{ value: 0; changed(value) => {{ root.slider-changed(value); }} }}"
        )
    if icon and icon in MOBILE_ICON_NAMES:
        lines.append(f"{pad}}}")


# 手机端界面图标：从 OsmAnd 源码的 Android vector drawable 导出 SVG，
# 再由 `ferrisnav probe-icon-export` 栅格化为 ui/icons/*.png 供 Slint @image-url 使用。
# 只取高频 ic_* 动作图标，避免把 2492 个 drawable 全部塞进 UI。
MOBILE_ICON_NAMES = list(dict.fromkeys([
    "ic_map", "ic_action_car_dark", "ic_action_settings", "ic_overflow_menu_white",
    "ic_action_info_dark", "ic_world_globe_dark", "ic_action_search_dark",
    "ic_arrow_back", "ic_arrow_forward", "ic_action_arrow_down", "ic_action_arrow_up",
    "ic_action_close", "ic_action_close_rounded", "ic_action_plus", "ic_action_remove",
    "ic_action_done", "ic_action_edit_dark", "ic_action_favorite", "ic_action_folder",
    "ic_action_coordinates_latitude", "ic_action_polygom_dark",
    "ic_direction_arrow", "ic_action_time_16",
    "ic_action_distance_16", "ic_action_item_move", "ic_action_rec_stop",
]))
ANDROID_NS = "http://schemas.android.com/apk/res/android"


def export_mobile_icons() -> None:
    out_dir = ROOT / "ui" / "icons" / "svg"
    out_dir.mkdir(parents=True, exist_ok=True)
    drawables: dict[str, Path] = {}
    for folder in sorted(ANDROID.glob("res/drawable*")):
        if folder.is_dir():
            for path in folder.glob("*.xml"):
                drawables.setdefault(path.stem, path)
    made = 0
    for name in MOBILE_ICON_NAMES:
        path = drawables.get(name)
        if not path:
            continue
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError:
            continue
        vw = float(root.get(f"{{{ANDROID_NS}}}viewportWidth") or 24)
        vh = float(root.get(f"{{{ANDROID_NS}}}viewportHeight") or 24)
        paths: list[str] = []
        for el in root.iter():
            if local_name(el.tag) != "path":
                continue
            data = el.get(f"{{{ANDROID_NS}}}pathData")
            if not data:
                continue
            fill = el.get(f"{{{ANDROID_NS}}}fillColor") or "#37474f"
            # Android 深色主题图标多为纯白，Slint 浅色窗口上不可见 → 换成深灰。
            if fill.startswith("@") or fill.lower() in ("#fff", "#ffffff", "#ffffffff"):
                fill = "#37474f"
            paths.append(f'<path d="{esc(data)}" fill="{fill}"/>')
        if not paths:
            continue
        svg = (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {vw:g} {vh:g}" '
            f'width="{vw:g}" height="{vh:g}">' + "".join(paths) + "</svg>"
        )
        (out_dir / f"{name}.svg").write_text(svg, encoding="utf-8")
        made += 1
    print(f"icons: {made} svg -> {out_dir}")


# 手机端页面分组：显示顺序即索引，分类按文件名优先级匹配（先弹窗、后设置/菜单/导航）。
# 这样 1070 个 layout 不再是平铺长列表，而是可在手机上切换的设置/菜单/弹窗页面。
MOBILE_PAGES = ["地图", "导航", "设置", "菜单", "弹窗", "其它"]
MOBILE_RULES = [
    (4, re.compile(r"dialog|alert|confirmation|bottom_sheet|sheet")),
    (2, re.compile(r"setting|pref|config")),
    (3, re.compile(r"menu|drawer|context")),
    (1, re.compile(r"map|route|nav|search|widget|card")),
]


def mobile_page(rel: str) -> int:
    name = rel.rsplit("/", 1)[-1].lower()
    for idx, pattern in MOBILE_RULES:
        if pattern.search(name):
            return idx
    return len(MOBILE_PAGES) - 1


def emit_panel(lines: list[str], pad: str, x: int, y: int, width: int, height: int) -> None:
    """双形态共用的管理面板浮层：顶部页签 + 输入框 + 滚动行/动作列表 + 轮询 Timer。"""
    tab_rows = [
        [("收藏", "favorites"), ("历史", "history"), ("标记", "markers"),
         ("停车", "parking"), ("GPX", "gpx")],
        [("图层", "layers"), ("设置", "settings"), ("下载", "downloads"),
         ("语音", "voice"), ("工具", "tools")],
    ]
    lines += [
        f'{pad}if root.panel-open : Rectangle {{',
        f'{pad}    x: {x}px; y: {y}px; width: {width}px; height: {height}px;',
        f'{pad}    background: rgba(255, 255, 255, 0.98); border-radius: 10px;',
        f'{pad}    border-width: 1px; border-color: #90a4ae;',
        f'{pad}    VerticalLayout {{',
        f'{pad}        padding: 10px; spacing: 6px;',
        f'{pad}        HorizontalLayout {{ spacing: 6px;',
        f'{pad}            Text {{ text: root.panel-title; font-size: 18px; vertical-alignment: center; }}',
        f'{pad}            Button {{ text: "关闭"; clicked => {{ root.panel-closed(); }} }}',
        f'{pad}        }}',
    ]
    for row in tab_rows:
        lines.append(f'{pad}        HorizontalLayout {{ spacing: 4px;')
        for label, key in row:
            lines.append(
                f'{pad}            Button {{ text: "{label}"; clicked => {{ root.panel-opened("{key}"); }} }}'
            )
        lines.append(f'{pad}        }}')
    lines += [
        f'{pad}        if root.panel-show-input : HorizontalLayout {{ spacing: 4px;',
        f'{pad}            LineEdit {{ text: root.panel-input; placeholder-text: root.panel-placeholder; accepted(t) => {{ root.panel-input-submitted(t); }} }}',
        f'{pad}            Button {{ text: "确定"; clicked => {{ root.panel-input-submitted(root.panel-input); }} }}',
        f'{pad}        }}',
        f'{pad}        ScrollView {{',
        f'{pad}            VerticalLayout {{ spacing: 4px;',
        f'{pad}                for l[idx] in root.panel-lines : HorizontalLayout {{ spacing: 4px;',
        f'{pad}                    Button {{ text: l; clicked => {{ root.panel-row-activated(idx); }} }}',
        f'{pad}                    if root.panel-deletable : Button {{ text: "删除"; clicked => {{ root.panel-row-deleted(idx); }} }}',
        f'{pad}                }}',
        f'{pad}                for a[idx] in root.panel-actions : Button {{ text: a; clicked => {{ root.panel-action-activated(idx); }} }}',
        f'{pad}            }}',
        f'{pad}        }}',
        f'{pad}        Timer {{ interval: 1s; running: root.panel-open; triggered => {{ root.panel-polled(); }} }}',
        f'{pad}    }}',
        f'{pad}}}',
    ]


PANEL_PROPERTIES = [
    "    in-out property <bool> panel-open: false;",
    '    in-out property <string> panel-title: "管理面板";',
    "    in-out property <[string]> panel-actions: [];",
    "    in-out property <[string]> panel-lines: [];",
    '    in-out property <string> panel-input: "";',
    '    in-out property <string> panel-placeholder: "输入内容…";',
    "    in-out property <bool> panel-deletable: false;",
    "    in-out property <bool> panel-show-input: false;",
    "    callback panel-closed();",
    "    callback panel-opened(string);",
    "    callback panel-tab-activated(int);",
    "    callback panel-action-activated(int);",
    "    callback panel-row-activated(int);",
    "    callback panel-row-deleted(int);",
    "    callback panel-input-submitted(string);",
    "    callback panel-polled();",
]


def generate_mobile() -> None:
    page_icons = [
        "ic_map", "ic_action_car_dark", "ic_action_settings",
        "ic_overflow_menu_white", "ic_action_info_dark", "ic_world_globe_dark",
    ]
    PAGE_ICONS = page_icons  # noqa: N806 - 生成脚本内的页面→图标映射
    # 地图页（0）由主地图 UI 自己构造，目录只填 1~5 页。
    buckets: dict[int, list[str]] = {idx: [] for idx in range(1, len(MOBILE_PAGES))}
    count = 0

    for path in sorted(ANDROID.glob("res/layout*/*.xml")):
        nodes = parse_layout(path)
        if not nodes:
            continue
        rel = path.relative_to(ANDROID).as_posix()
        body: list[str] = []
        for node in nodes:
            before = len(body)
            emit_node(node, body, 12)
            if len(body) > before:
                count += 1
        # 只有标题、没有真实控件的 section 不生成（节点被 gone/空布局/空文案过滤）。
        if any(not line.strip().startswith("//") for line in body):
            section = [f"            // === {rel} ===",
                       f'            Text {{ text: "=== {esc(rel)} ==="; font-size: 13px; }}']
            section.extend(body)
            buckets[mobile_page(rel)].extend(section)

    # 菜单 XML 的 item 归入「菜单」页，保留原有可点击行为。
    for path in sorted(ANDROID.glob("res/menu*/*.xml")):
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError:
            continue
        rel = path.relative_to(ANDROID).as_posix()
        items: list[str] = []
        for item in root.iter():
            if local_name(item.tag) != "item":
                continue
            a = element_attrs(item)
            title = resolve_text(a.get("title"), None, clean_id(a.get("id", "")), "Button")
            items.append(
                f'            Button {{ text: "{esc(title)}"; '
                f'clicked => {{ root.control-activated("{esc(title)}"); }} }}'
            )
            count += 1
        if items:
            section = [f"            // === {rel} ===",
                       f'            Text {{ text: "=== {esc(rel)} ==="; font-size: 13px; }}']
            section.extend(items)
            buckets[3].extend(section)

    lines = [
        "// 由 tools/gen_ui_from_osmand.py 从 E:/Osmand/OsmAnd/OsmAnd 自动生成，请勿手改。",
        'import { Button, LineEdit, CheckBox, ComboBox, Slider, ScrollView } from "std-widgets.slint";',
        "",
        "// OsmAnd Android 手机形态（APK oracle: base.apk 4.12.0）。",
        "// 全部 layout/menu 控件按地图/导航/设置/菜单/弹窗/其它分页；include 已递归展开，",
        "// @string 已解析为简体中文；页面切换与标题/状态文案由 ui_mobile.rs 驱动。",
        "export component MobileApp inherits Window {",
        "    width: 480px;",
        "    height: 800px;",
        '    title: "OsmAnd 手机端（Slint 复刻）";',
        '    in-out property <string> hint: "点击顶部按钮切换页面";',
        '    in-out property <string> page-title: "地图";',
        "    in-out property <int> page: 0;",
        "    in-out property <image> map-frame;",
        "    in-out property <[string]> search-results: [];",
        '    in-out property <string> route-text: "尚未规划路线";',
        "    property <length> drag-last-x: 0px;",
        "    property <length> drag-last-y: 0px;",
        "    callback locate-pressed();",
        "    callback control-activated(string);",
        "    callback page-selected(int);",
        "    callback search-submitted(string);",
        "    callback combo-selected(string);",
        "    callback slider-changed(float);",
        "    callback result-focused(int);",
        "    callback result-destination(int);",
        "    callback route-started();",
        "    callback route-stopped();",
        "    callback map-panned(float, float);",
        "    callback map-clicked(float, float, float, float);",
        *PANEL_PROPERTIES,
        "",
        "    Rectangle {",
        "        width: 100%; height: 100%;",
        "    VerticalLayout {",
        "        spacing: 4px;",
    ]
    # 两行导航条（每行 3 页），图标取自 OsmAnd 官方 vector drawable。
    for start in (0, 3):
        lines.append("        HorizontalLayout {")
        lines.append("            spacing: 2px;")
        for idx in range(start, start + 3):
            title = MOBILE_PAGES[idx]
            icon = PAGE_ICONS[idx]
            lines.append("            HorizontalLayout {")
            lines.append(
                f'                Image {{ source: @image-url("icons/{icon}.png"); width: 14px; height: 14px; }}'
            )
            lines.append(
                f'                Button {{ text: "{title}"; clicked => {{ root.page-selected({idx}); }} }}'
            )
            lines.append("            }")
        lines.append("        }")
    lines.append("        HorizontalLayout {")
    lines.append("            spacing: 4px;")
    for idx, icon in enumerate(PAGE_ICONS):
        lines.append(
            f'            if root.page == {idx} : Image {{ source: @image-url("icons/{icon}.png"); width: 24px; height: 24px; }}'
        )
    lines.append('            Text { text: root.page-title; font-size: 18px; }')
    lines.append('            Button { text: "管理"; clicked => { root.panel-opened("settings"); } }')
    lines.append("        }")
    # 地图页：真实 OBF 帧铺满 + 悬浮控件（搜索栏 / 缩放 / 定位），接近 OsmAnd 主界面形态。
    lines += [
        "",
        "        if root.page == 0 : Rectangle {",
        "            vertical-stretch: 1;",
        "            Image { source: root.map-frame; width: 100%; height: 100%; }",
        "            // 地图手势层：拖动平移、点击查询、滚轮缩放。",
        "            map-touch := TouchArea {",
        "                width: 100%; height: 100%;",
        "                pointer-event(event) => {",
        "                    if (event.kind == PointerEventKind.down) {",
        "                        root.drag-last-x = map-touch.mouse-x;",
        "                        root.drag-last-y = map-touch.mouse-y;",
        "                    }",
        "                }",
        "                moved => {",
        "                    root.map-panned((map-touch.mouse-x - root.drag-last-x) / map-touch.width * 480, (map-touch.mouse-y - root.drag-last-y) / map-touch.height * 640);",
        "                    root.drag-last-x = map-touch.mouse-x;",
        "                    root.drag-last-y = map-touch.mouse-y;",
        "                }",
        "                clicked => { root.map-clicked(map-touch.pressed-x / map-touch.width * 480, map-touch.pressed-y / map-touch.height * 640, 480, 640); }",
        "                scroll-event(event) => {",
        "                    if (event.delta-y < 0) { root.control-activated(\"放大\"); }",
        "                    else if (event.delta-y > 0) { root.control-activated(\"缩小\"); }",
        "                    return accept;",
        "                }",
        "            }",
        "            // 顶部悬浮搜索栏",
        "            Rectangle {",
        "                x: 8px; y: 8px; width: parent.width - 16px; height: 40px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 6px;",
        "                HorizontalLayout {",
        "                    padding-left: 10px; padding-right: 10px; spacing: 8px;",
        '                    Image { source: @image-url("icons/ic_action_search_dark.png"); width: 18px; height: 18px; }',
        '                    search-input := LineEdit { text: ""; placeholder-text: "搜索地点…"; accepted(value) => { root.search-submitted(value); } }',
        '                    Button { text: "搜索"; clicked => { root.search-submitted(search-input.text); } }',
        "                }",
        "            }",
        "            // 类别快捷 chips（点击触发类别 POI 搜索）。",
        "            Rectangle {",
        "                x: 8px; y: 52px; width: parent.width - 76px; height: 30px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 6px;",
        "                HorizontalLayout { padding: 2px; spacing: 2px;",
        '                    Button { text: "加油站"; clicked => { root.control-activated("加油站"); } }',
        '                    Button { text: "停车场"; clicked => { root.control-activated("停车场"); } }',
        '                    Button { text: "美食"; clicked => { root.control-activated("美食"); } }',
        '                    Button { text: "酒店"; clicked => { root.control-activated("酒店"); } }',
        "                }",
        "            }",
        "            // 搜索结果列表：点击条目定位，点「终点」设为路线目的地。",
        "            if root.search-results.length > 0 : Rectangle {",
        "                x: 8px; y: 88px; width: parent.width - 76px; height: 150px;",
        "                background: rgba(255, 255, 255, 0.95); border-radius: 6px;",
        "                VerticalLayout { padding: 4px; spacing: 4px;",
        "                    ScrollView {",
        "                        VerticalLayout { spacing: 4px;",
        "                            for r[idx] in root.search-results : HorizontalLayout { spacing: 4px;",
        "                                Button { text: r; clicked => { root.result-focused(idx); } }",
        "                                Button { text: \"终点\"; clicked => { root.result-destination(idx); } }",
        "                            }",
        "                        }",
        "                    }",
        "                }",
        "            }",
        "            // 右侧悬浮缩放按钮",
        "            Rectangle {",
        "                x: parent.width - 52px; y: 60px; width: 44px; height: 92px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 6px;",
        "                VerticalLayout {",
        '                    Button { text: "+"; clicked => { root.control-activated("放大"); } }',
        '                    Button { text: "−"; clicked => { root.control-activated("缩小"); } }',
        "                }",
        "            }",
        "            // 罗盘/正北朝上按钮。",
        "            Rectangle {",
        "                x: parent.width - 52px; y: 160px; width: 44px; height: 40px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 6px;",
        '                Button { text: "北"; clicked => { root.control-activated("正北朝上"); } }',
        "            }",
        "            // 底部路线/导航 HUD",
        "            Rectangle {",
        "                x: 8px; y: parent.height - 124px; width: parent.width - 76px; height: 66px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 6px;",
        "                VerticalLayout { padding: 4px; spacing: 2px;",
        "                    Text { text: root.route-text; font-size: 12px; overflow: elide; }",
        "                    HorizontalLayout { spacing: 4px;",
        '                        Button { text: "出发"; clicked => { root.route-started(); } }',
        '                        Button { text: "停止"; clicked => { root.route-stopped(); } }',
        '                        Button { text: "配置"; clicked => { root.panel-opened("settings"); } }',
        "                    }",
        "                }",
        "            }",
        "            // 右下悬浮定位按钮",
        "            Rectangle {",
        "                x: parent.width - 60px; y: parent.height - 60px; width: 48px; height: 48px;",
        "                background: rgba(255, 255, 255, 0.92); border-radius: 24px;",
        '                Image { source: @image-url("icons/ic_map.png"); width: 26px; height: 26px; x: 11px; y: 11px; }',
        "                TouchArea { clicked => { root.locate-pressed(); } }",
        "            }",
        "        }",
    ]
    for idx in range(1, len(MOBILE_PAGES)):
        lines += [
            f"        if root.page == {idx} : ScrollView {{",
            "            VerticalLayout {",
            "                spacing: 4px;",
        ]
        lines.extend(buckets[idx])
        lines += [
            "            }",
            "        }",
            "",
        ]
    lines += [
        '        Text { text: root.hint; font-size: 12px; }',
        "    }",
    ]
    emit_panel(lines, "        ", 12, 84, 456, 620)
    lines += [
        "    }",
        "}",
        "",
    ]
    _ = OUT_MOBILE.write_text("\n".join(lines), encoding="utf-8")
    print(f"mobile: {count} controls in {len(MOBILE_PAGES)} pages -> {OUT_MOBILE}")


DESKTOP_EXTRA = [
    "搜索地点…", "加油站", "停车场", "美食", "酒店", "厕所", "超市", "地铁站", "景点",
    "结果", "收藏", "历史", "常规", "地形", "3D 视图", "确定", "取消", "关闭",
    "我的位置", "放大", "缩小", "正北朝上", "主菜单", "搜索地点（也可用 Ctrl+F）",
]


def java_ui_strings() -> list[tuple[str, str]]:
    found: list[tuple[str, str]] = []
    seen: set[str] = set()
    for path in sorted(DESKTOP.glob("src/main/**/*.java")):
        try:
            source = path.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        rel = path.relative_to(DESKTOP).as_posix()
        for match in JAVA_LITERAL.finditer(source):
            raw = match.group(1)
            text = raw.replace('\\"', '"').replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")
            text = text.strip()
            if not CJK.search(text) or len(text) > 160 or text in seen:
                continue
            seen.add(text)
            found.append((rel, text))
    return found


# 桌面端控件目录复用手机端图标集：按文案关键词映射到同一套 MOBILE_ICON_NAMES。
# 顺序敏感，先匹配到的优先；所有取值都必须在手机端图标集内（PNG 已随手机端移植导出）。
TEXT_ICON_HINTS: list[tuple[tuple[str, ...], str]] = [
    (("搜索", "查找"), "ic_action_search_dark"),
    (("收藏", "书签"), "ic_action_favorite"),
    (("设置", "偏好", "单位", "语言"), "ic_action_settings"),
    (("关闭",), "ic_action_close"),
    (("取消",), "ic_action_close_rounded"),
    (("删除", "移除", "清除"), "ic_action_remove"),
    (("添加", "新建", "放大", "增加"), "ic_action_plus"),
    (("缩小",), "ic_action_remove"),
    (("返回", "上一步"), "ic_arrow_back"),
    (("前进", "下一步"), "ic_arrow_forward"),
    (("地图", "图层"), "ic_map"),
    (("导航", "驾车", "出行"), "ic_action_car_dark"),
    (("路线", "行程", "转向"), "ic_direction_arrow"),
    (("信息", "关于", "帮助"), "ic_action_info_dark"),
    (("世界", "全球", "昼夜"), "ic_world_globe_dark"),
    (("菜单", "主菜单"), "ic_overflow_menu_white"),
    (("完成", "确定", "保存", "应用"), "ic_action_done"),
    (("编辑", "重命名", "复制"), "ic_action_edit_dark"),
    (("停止", "录制", "记录"), "ic_action_rec_stop"),
    (("时间", "计时"), "ic_action_time_16"),
    (("距离", "里程"), "ic_action_distance_16"),
    (("文件夹", "目录", "下载"), "ic_action_folder"),
    (("纬度", "坐标", "经度"), "ic_action_coordinates_latitude"),
    (("区域", "多边形", "边界"), "ic_action_polygom_dark"),
    (("移动", "排序"), "ic_action_item_move"),
    (("向下",), "ic_action_arrow_down"),
    (("向上",), "ic_action_arrow_up"),
]


def icon_for_text(text: str) -> str:
    """按文案语义返回手机端图标名（必须在 MOBILE_ICON_NAMES 内），无匹配返回空串。"""
    for keywords, icon in TEXT_ICON_HINTS:
        if icon not in MOBILE_ICON_NAMES:
            continue
        if any(word in text for word in keywords):
            return icon
    return ""


def desktop_kind(text: str) -> str:
    if any(word in text for word in ("显示", "启用", "自动", "跟随", "仅已", "不播报", "在线路由")):
        return "CheckBox"
    if text.endswith("…") or any(word in text for word in (
        "加载", "模拟", "系统定位", "串口", "NMEA", "地图朝向", "出行方式", "昼夜",
        "图层", "收藏", "轨迹", "路线", "导出", "避让", "地形设置", "3D 视图设置",
        "网格", "测量", "设置", "帮助", "关于", "退出", "下载", "导入", "清除",
        "关闭", "确定", "取消", "应用", "全屏", "搜索", "放大", "缩小", "我的位置",
        "正北", "反向路线", "添加", "删除", "新建", "重命名", "复制", "折叠", "展开",
        "更新", "记录", "停止", "开始", "沿路线", "按坐标", "结束", "撤销", "查看",
        "标记", "停车点", "区域", "样式", "缓存", "全选", "全不选", "设为", "移动",
    )):
        return "Button"
    return "Text"


def generate_desktop() -> None:
    # 布局参考 nav-desktop（ChromeLayout：地图铺满 + 绝对定位悬浮岛）与 OsmAnd 手机端：
    # 左上搜索栏/类别 chips、右侧 8 颗圆钮、左下路线卡、底部状态条/坐标读数；
    # 全部控件文案收进「控件目录」悬浮面板，由右侧菜单钮开关，不丢失原有内容。
    lines = [
        "// 由 tools/gen_ui_from_osmand.py 从 E:/Osmand/nav-desktop 自动生成，请勿手改。",
        'import { Button, LineEdit, CheckBox, ScrollView } from "std-widgets.slint";',
        "",
        "// nav-desktop 桌面形态：地图铺满 + 悬浮控件岛；全量控件文案收进可开关的「控件目录」。",
        "// 布局参考 ChromeLayout.java + OsmAnd 手机端，文案来自 src/main/**/*.java 的中文字符串。",
        "export component DesktopApp inherits Window {",
        "    width: 1280px;",
        "    height: 800px;",
        '    title: "OsmAnd 桌面导航（Slint 复刻）";',
        '    in-out property <string> hint: "点右侧菜单展开控件目录，点左上放大镜展开搜索";',
        "    in-out property <image> map-frame;",
        "    in-out property <bool> search-open: true;",
        "    in-out property <bool> catalog-open: false;",
        '    in-out property <string> coord-text: "22.19870°N  113.54390°E";',
        '    in-out property <string> map-info: "zoom 15 · Macao_asia.obf";',
        "    in-out property <string> search-text: \"\";",
        "    in-out property <[string]> search-results: [];",
        "    in-out property <string> route-text: \"尚未规划路线\";",
        "    property <length> drag-last-x: 0px;",
        "    property <length> drag-last-y: 0px;",
        "    callback locate-pressed();",
        "    callback control-activated(string);",
        "    callback search-toggled();",
        "    callback catalog-toggled();",
        "    callback search-submitted(string);",
        "    callback result-focused(int);",
        "    callback result-destination(int);",
        "    callback route-started();",
        "    callback route-stopped();",
        "    callback map-panned(float, float);",
        "    callback map-clicked(float, float, float, float);",
        *PANEL_PROPERTIES,
        "",
        # 根 FocusScope 保证 Ctrl+F 在任何子控件聚焦时都能被捕获。
        "    forward-focus: keys;",
        "    keys := FocusScope {",
        "        focus-on-click: false;",
        "        capture-key-pressed(event) => {",
        "            // Ctrl+F：打开搜索框",
        "            if (event.modifiers.control && (event.text == \"f\" || event.text == \"F\")) {",
        "                root.search-open = true;",
        "                search-input.focus();",
        "                return accept;",
        "            }",
        "            // Ctrl+S：截图保存",
        "            if (event.modifiers.control && (event.text == \"s\" || event.text == \"S\")) {",
        "                root.control-activated(\"screenshot\");",
        "                return accept;",
        "            }",
        "            // Ctrl+L：定位到 GPS 当前位置",
        "            if (event.modifiers.control && (event.text == \"l\" || event.text == \"L\")) {",
        "                root.control-activated(\"my-location\");",
        "                return accept;",
        "            }",
        "            // +/-：缩放",
        "            if (event.text == \"=\" || event.text == \"+\") {",
        "                root.control-activated(\"zoom-in\");",
        "                return accept;",
        "            }",
        "            if (event.text == \"-\") {",
        "                root.control-activated(\"zoom-out\");",
        "                return accept;",
        "            }",
        "            // 方向键：平移地图",
        "            if (event.text == \"↑\") { root.control-activated(\"pan-up\"); return accept; }",
        "            if (event.text == \"↓\") { root.control-activated(\"pan-down\"); return accept; }",
        "            if (event.text == \"←\") { root.control-activated(\"pan-left\"); return accept; }",
        "            if (event.text == \"→\") { root.control-activated(\"pan-right\"); return accept; }",
        "            return reject;",
        "        }",
        "",
        "    // 底层：真实 OBF 地图帧铺满整个窗口。",
        "    Image { source: root.map-frame; width: 100%; height: 100%; }",
        "",
        "    // 地图手势层：拖动平移、点击查询、滚轮缩放。",
        "    map-touch := TouchArea {",
        "        width: 100%; height: 100%;",
        "        pointer-event(event) => {",
        "            if (event.kind == PointerEventKind.down) {",
        "                root.drag-last-x = map-touch.mouse-x;",
        "                root.drag-last-y = map-touch.mouse-y;",
        "            }",
        "        }",
        "        moved => {",
        "            root.map-panned((map-touch.mouse-x - root.drag-last-x) / map-touch.width * 1280, (map-touch.mouse-y - root.drag-last-y) / map-touch.height * 800);",
        "            root.drag-last-x = map-touch.mouse-x;",
        "            root.drag-last-y = map-touch.mouse-y;",
        "        }",
        "        clicked => { root.map-clicked(map-touch.pressed-x / map-touch.width * 1280, map-touch.pressed-y / map-touch.height * 800, 1280, 800); }",
        "        scroll-event(event) => {",
        "            if (event.delta-y < 0) { root.control-activated(\"放大\"); }",
        "            else if (event.delta-y > 0) { root.control-activated(\"缩小\"); }",
        "            return accept;",
        "        }",
        "    }",
        "",
        "    // 左上搜索栏（展开态）：放大镜 + 输入框 + 收起钮。",
        "    Rectangle { visible: root.search-open;",
        "        x: 12px; y: 12px; width: 560px; height: 46px;",
        "        background: rgba(255, 255, 255, 0.94); border-radius: 8px;",
        "        HorizontalLayout {",
        "            padding-left: 8px; padding-right: 8px; spacing: 6px;",
        '            Image { source: @image-url("icons/ic_action_search_dark.png"); width: 20px; height: 20px; }',
        '            search-input := LineEdit { placeholder-text: "搜索地点…"; text: root.search-text; edited(text) => { root.search-text = text; } accepted(text) => { root.search-submitted(text); } }',
        '            Button { text: "搜索"; clicked => { root.search-submitted(root.search-text); } }',
        '            Button { text: "×"; clicked => { root.toggle-search(); } }',
        "        }",
        "    }",
        "    // 类别 chips 条（展开态）。",
        "    Rectangle { visible: root.search-open;",
        "        x: 12px; y: 64px; width: 560px; height: 38px;",
        "        background: rgba(255, 255, 255, 0.92); border-radius: 8px;",
        "        HorizontalLayout { padding: 4px; spacing: 4px;",
    ]
    for chip in ("加油站", "停车场", "美食", "酒店", "厕所", "超市", "地铁站", "景点"):
        lines.append(
            f'            Button {{ text: "{chip}"; clicked => {{ root.control-activated("{chip}"); }} }}'
        )
    lines += [
        "        }",
        "    }",
        "    // 搜索结果列表：点击条目定位，点「终点」设为路线目的地。",
        "    if root.search-open && root.search-results.length > 0 : Rectangle {",
        "        x: 12px; y: 108px; width: 560px; height: 210px;",
        "        background: rgba(255, 255, 255, 0.95); border-radius: 8px;",
        "        VerticalLayout { padding: 6px; spacing: 4px;",
        "            ScrollView {",
        "                VerticalLayout { spacing: 4px;",
        "                    for r[idx] in root.search-results : HorizontalLayout { spacing: 6px;",
        "                        Button { text: r; clicked => { root.result-focused(idx); } }",
        "                        Button { text: \"终点\"; clicked => { root.result-destination(idx); } }",
        "                    }",
        "                }",
        "            }",
        "        }",
        "    }",
        "    // 收起态搜索圆钮。",
        "    if !root.search-open : Rectangle {",
        "        x: 12px; y: 12px; width: 46px; height: 46px;",
        "        background: rgba(255, 255, 255, 0.94); border-radius: 23px;",
        '        Image { source: @image-url("icons/ic_action_search_dark.png"); width: 24px; height: 24px; x: 11px; y: 11px; }',
        "        TouchArea { clicked => { root.toggle-search(); } }",
        "    }",
        "    // 右侧圆钮列：定位 / 放大 / 缩小 / 正北 / 路线 / 网格 / 昼夜 / 菜单。",
    ]
    # (图标, 点击动作)；菜单钮切换控件目录浮层。
    right_buttons = [
        ("ic_map", 'root.locate-pressed();'),
        ("ic_action_plus", 'root.control-activated("放大");'),
        ("ic_action_remove", 'root.control-activated("缩小");'),
        ("ic_direction_arrow", 'root.control-activated("正北朝上");'),
        ("ic_action_car_dark", 'root.control-activated("路线");'),
        ("ic_world_globe_dark", 'root.control-activated("网格");'),
        ("ic_action_info_dark", 'root.control-activated("夜间");'),
        ("ic_overflow_menu_white", 'root.catalog-toggled();'),
        ("ic_action_settings", 'root.panel-opened("settings");'),
    ]
    for i, (icon, action) in enumerate(right_buttons):
        y = 12 + i * 56
        lines += [
            "    Rectangle {",
            f"        x: 1216px; y: {y}px; width: 46px; height: 46px;",
            "        background: rgba(255, 255, 255, 0.94); border-radius: 23px;",
            f'        Image {{ source: @image-url("icons/{icon}.png"); width: 24px; height: 24px; x: 11px; y: 11px; }}',
            f"        TouchArea {{ clicked => {{ {action} }} }}",
            "    }",
        ]
    lines += [
        "    // 左下路线/导航 HUD 卡。",
        "    Rectangle {",
        "        x: 12px; y: 690px; width: 480px; height: 96px;",
        "        background: rgba(255, 255, 255, 0.94); border-radius: 8px;",
        "        VerticalLayout { padding: 8px; spacing: 2px;",
        "            Text { text: root.route-text; font-size: 14px; overflow: elide; }",
        "            Text { text: root.hint; font-size: 12px; overflow: elide; }",
        "            HorizontalLayout { spacing: 6px;",
        '                Button { text: "出发"; clicked => { root.route-started(); } }',
        '                Button { text: "停止"; clicked => { root.route-stopped(); } }',
        "            }",
        "        }",
        "    }",
        "    // 右下坐标读数卡。",
        "    Rectangle {",
        "        x: 1000px; y: 690px; width: 268px; height: 76px;",
        "        background: rgba(255, 255, 255, 0.9); border-radius: 8px;",
        "        VerticalLayout { padding: 8px;",
        '            Text { text: root.coord-text; font-size: 14px; overflow: elide; }',
        '            Text { text: root.map-info; font-size: 12px; overflow: elide; }',
        "        }",
        "    }",
        "    // 控件目录浮层（右侧菜单钮开关）。",
        "    if root.catalog-open : Rectangle {",
        "        x: 250px; y: 48px; width: 740px; height: 620px;",
        "        background: rgba(255, 255, 255, 0.97); border-radius: 8px;",
        "        VerticalLayout { padding: 8px; spacing: 4px;",
        "            ScrollView {",
        "                VerticalLayout { spacing: 4px;",
    ]

    seen: set[str] = set()
    count = 0

    def emit(text: str) -> None:
        nonlocal count
        if text in seen:
            return
        seen.add(text)
        kind = desktop_kind(text)
        comment = text.splitlines()[0][:60]
        lines.append(f'            // {esc(comment)}')
        safe = esc(text)
        icon = icon_for_text(text)
        if icon:
            # 复用手机端图标：文案与图标并排，沿用同一套 ui/icons/*.png。
            lines.append('            HorizontalLayout { spacing: 6px;')
            lines.append(
                f'                Image {{ source: @image-url("icons/{icon}.png"); width: 16px; height: 16px; }}'
            )
            pad = "                "
        else:
            pad = "            "
        if kind == "Button":
            lines.append(f'{pad}Button {{ text: "{safe}"; clicked => {{ root.control-activated("{safe}"); }} }}')
        elif kind == "CheckBox":
            lines.append(f'{pad}CheckBox {{ text: "{safe}"; checked: false; toggled => {{ root.control-activated("{safe}"); }} }}')
        else:
            lines.append(f'{pad}Text {{ text: "{safe}"; }}')
        if icon:
            lines.append('            }')
        count += 1

    lines.append('            Text { text: "=== 核心壳 / 快捷项 ==="; font-size: 13px; }')
    for text in DESKTOP_EXTRA:
        emit(text)

    current_file = ""
    for rel, text in java_ui_strings():
        if rel != current_file:
            current_file = rel
            lines.append(f'            // === {rel} ===')
            lines.append(f'            Text {{ text: "=== {esc(rel)} ==="; font-size: 13px; }}')
        emit(text)

    lines += [
        "                }",
        "            }",
        '            Button { text: "关闭目录"; clicked => { root.catalog-toggled(); } }',
        "        }",
        "    }",
    ]
    emit_panel(lines, "    ", 300, 70, 680, 640)
    lines += [
        "    }",
        # 收起搜索栏后把焦点还给根 FocusScope，保证 Ctrl+F 仍能被捕获。
        "    public function toggle-search() {",
        "        root.search-toggled();",
        "        if (root.search-open) {",
        "            search-input.focus();",
        "        } else {",
        "            keys.focus();",
        "        }",
        "    }",
        "}",
        "",
    ]
    _ = OUT_DESKTOP.write_text("\n".join(lines), encoding="utf-8")
    print(f"desktop: {count} controls -> {OUT_DESKTOP}")


if __name__ == "__main__":
    generate_desktop()
    export_mobile_icons()
    generate_mobile()
