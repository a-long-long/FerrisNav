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


def resolve_text(value: str | None, design: str | None, ident: str) -> str:
    if value:
        if value.startswith("@string/"):
            name = value.split("/", 1)[1]
            return ZH_STRINGS.get(name) or EN_STRINGS.get(name) or name
        if value.startswith("@android:string/"):
            return value.split("/", 1)[1]
        if value.startswith("@"):
            return value
        return value
    if design:
        return design
    return ident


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
    value = attrs.get("text") or attrs.get("hint") or attrs.get("contentDescription")
    design = attrs.get("tools:text")
    text = resolve_text(value, design, ident)
    visible = attrs.get("visibility", "visible") != "gone"

    node: Node = {
        "kind": kind,
        "id": ident,
        "text": text,
        "tag": tag,
        "visible": visible,
        "children": [child for group in children for child in group],
    }
    return [node]


def emit_node(node: Node, lines: list[str], indent: int) -> None:
    pad = " " * indent
    kind = node["kind"]
    if not node["visible"]:
        lines.append(f"{pad}// gone: {node['tag']} {node['id']}")
    if kind in {"vbox", "hbox"}:
        layout = "VerticalLayout" if kind == "vbox" else "HorizontalLayout"
        lines.append(f"{pad}{layout} {{")
        lines.append(f"{pad}    spacing: 2px;")
        for child in node["children"]:
            emit_node(child, lines, indent + 4)
        lines.append(f"{pad}}}")
        return

    comment = f"// {node['tag']}" + (f" #{node['id']}" if node["id"] else "")
    lines.append(f"{pad}{comment}")
    text = esc(node["text"])
    if kind == "Text":
        lines.append(f'{pad}Text {{ text: "{text}"; }}')
    elif kind == "Button":
        lines.append(f'{pad}Button {{ text: "{text}"; clicked => {{ root.control-activated("{text}"); }} }}')
    elif kind == "LineEdit":
        lines.append(f'{pad}LineEdit {{ text: "{text}"; }}')
    elif kind == "CheckBox":
        lines.append(f'{pad}CheckBox {{ text: "{text}"; checked: false; toggled => {{ root.control-activated("{text}"); }} }}')
    elif kind == "ComboBox":
        lines.append(f'{pad}ComboBox {{ model: ["{text}"]; current-index: 0; }}')
    elif kind == "Slider":
        lines.append(f"{pad}Slider {{ value: 0; }}")


def generate_mobile() -> None:
    lines = [
        "// 由 tools/gen_ui_from_osmand.py 从 E:/Osmand/OsmAnd/OsmAnd 自动生成，请勿手改。",
        'import { Button, LineEdit, CheckBox, ComboBox, Slider, ScrollView } from "std-widgets.slint";',
        "",
        "// OsmAnd Android 手机形态：全部 layout/menu 控件目录 + 中文文案。",
        "// 逐控件结构来自 res/layout*/*.xml；include 已递归展开，@string 已解析为简体中文。",
        "export component MobileApp inherits Window {",
        "    width: 480px;",
        "    height: 800px;",
        '    title: "OsmAnd 手机端（Slint 复刻）";',
        '    in-out property <string> hint: "手机 UI 已加载 OsmAnd 控件目录";',
        "    in-out property <image> map-frame;",
        "    callback locate-pressed();",
        "    callback control-activated(string);",
        "    ScrollView {",
        "        VerticalLayout {",
        "            spacing: 4px;",
        '            Button { text: "我的位置（定位入口）"; clicked => { root.locate-pressed(); root.control-activated("我的位置"); } }',
        '            Image { source: root.map-frame; width: 240px; height: 400px; }',
    ]

    count = 0
    for path in sorted(ANDROID.glob("res/layout*/*.xml")):
        nodes = parse_layout(path)
        if not nodes:
            continue
        rel = path.relative_to(ANDROID).as_posix()
        lines.append(f"            // === {rel} ===")
        lines.append(f'            Text {{ text: "=== {esc(rel)} ==="; font-size: 13px; }}')
        for node in nodes:
            emit_node(node, lines, 12)
            count += 1

    # 菜单 XML（30 个扁平 item）作为独立段列出。
    for path in sorted(ANDROID.glob("res/menu*/*.xml")):
        try:
            root = ET.parse(path).getroot()
        except ET.ParseError:
            continue
        rel = path.relative_to(ANDROID).as_posix()
        lines.append(f"            // === {rel} ===")
        lines.append(f'            Text {{ text: "=== {esc(rel)} ==="; font-size: 13px; }}')
        for item in root.iter():
            if local_name(item.tag) != "item":
                continue
            a = element_attrs(item)
            title = resolve_text(a.get("title"), None, clean_id(a.get("id", "")))
            lines.append(f'            Button {{ text: "{esc(title)}"; clicked => {{ root.control-activated("{esc(title)}"); }} }}')
            count += 1

    lines += [
        "        }",
        "    }",
        "}",
        "",
    ]
    _ = OUT_MOBILE.write_text("\n".join(lines), encoding="utf-8")
    print(f"mobile: {count} controls -> {OUT_MOBILE}")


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
    lines = [
        "// 由 tools/gen_ui_from_osmand.py 从 E:/Osmand/nav-desktop 自动生成，请勿手改。",
        'import { Button, LineEdit, CheckBox, ScrollView } from "std-widgets.slint";',
        "",
        "// nav-desktop 桌面形态：主菜单 13 段、14 浮层、20+ 对话框的全部可见文案。",
        "// 控件文案来自 src/main/**/*.java 的中文字符串字面量，并补充主菜单/快捷芯片/右列按钮。",
        "export component DesktopApp inherits Window {",
        "    width: 1280px;",
        "    height: 800px;",
        '    title: "OsmAnd 桌面导航（Slint 复刻）";',
        '    in-out property <string> hint: "桌面 UI 已加载 nav-desktop 控件目录";',
        "    in-out property <image> map-frame;",
        "    callback locate-pressed();",
        "    callback control-activated(string);",
        "    ScrollView {",
        "        VerticalLayout {",
        "            spacing: 4px;",
        '            Button { text: "我的位置"; clicked => { root.locate-pressed(); root.control-activated("我的位置"); } }',
        '            Image { source: root.map-frame; width: 240px; height: 400px; }',
        '            LineEdit { text: "搜索地点…"; }',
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
        if kind == "Button":
            lines.append(f'            Button {{ text: "{safe}"; clicked => {{ root.control-activated("{safe}"); }} }}')
        elif kind == "CheckBox":
            lines.append(f'            CheckBox {{ text: "{safe}"; checked: false; toggled => {{ root.control-activated("{safe}"); }} }}')
        else:
            lines.append(f'            Text {{ text: "{safe}"; }}')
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
        "        }",
        "    }",
        "}",
        "",
    ]
    _ = OUT_DESKTOP.write_text("\n".join(lines), encoding="utf-8")
    print(f"desktop: {count} controls -> {OUT_DESKTOP}")


if __name__ == "__main__":
    generate_desktop()
    generate_mobile()
