#!/usr/bin/env python3
"""把 OsmAnd Android VectorDrawable XML (ic_*.xml) 转成 24x24 SVG。
用法：python tools/vectordrawable_to_svg.py
源：E:/Osmand/OsmAnd/OsmAnd/res/drawable/ic_*.xml
出：E:/FerrisNav/res/icons/ui/*.svg
"""
import os
import xml.etree.ElementTree as ET

SRC = r"E:\Osmand\OsmAnd\OsmAnd\res\drawable"
DST = r"E:\FerrisNav\res\icons\ui"

WANTED = [
    "ic_action_search_dark", "ic_navigation_drawer", "ic_action_gdirections_dark",
    "ic_action_layers", "ic_action_compass", "ic_action_my_location",
    "ic_action_settings", "ic_action_download", "ic_actions_menu",
    "ic_action_plus", "ic_action_close", "ic_action_save",
    "ic_action_2d", "ic_action_3d", "ic_action_favorite", "ic_action_waypoint",
    "ic_action_bearing", "ic_action_speed", "ic_action_alert", "ic_action_stop",
    "ic_action_arrow_up", "ic_action_arrow_down", "ic_action_help",
    "ic_action_folder_favorites", "ic_action_folder_tracks", "ic_action_flag",
    "ic_dashboard", "ic_action_map_update", "ic_action_track_recordable",
    "ic_action_plan_route", "ic_configure_screen_dark", "ic_action_settings",
    "ic_action_compass", "ic_action_start_navigation", "ic_zoom_in", "ic_zoom_out",
]


def convert(path: str) -> str:
    tree = ET.parse(path)
    root = tree.getroot()
    vp_w = root.get("android:viewportWidth", "24")
    vp_h = root.get("android:viewportHeight", "24")
    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 {vp_w} {vp_h}">',
        '  <g fill="#FFFFFF">',
    ]
    for el in root:
        tag = el.tag.split("}")[-1]
        if tag == "path":
            d = el.get("android:pathData", "")
            fill = el.get("android:fillColor", "#FFFFFF")
            fill = "#FFFFFF" if fill in ("#ffffff", "@android:color/white", "") else fill
            lines.append(f'    <path d="{d}" fill="{fill}"/>')
        elif tag == "group":
            # 简化：忽略 group transform，展开子 path
            for sub in el:
                if sub.tag.split("}")[-1] == "path":
                    lines.append(f'    <path d="{sub.get("android:pathData", "")}" fill="#FFFFFF"/>')
    lines += ["  </g>", "</svg>"]
    return "\n".join(lines)


def main() -> None:
    os.makedirs(DST, exist_ok=True)
    ok = 0
    for name in dict.fromkeys(WANTED):
        src = os.path.join(SRC, name + ".xml")
        if not os.path.isfile(src):
            print("MISS", name)
            continue
        with open(os.path.join(DST, name + ".svg"), "w", encoding="utf-8") as f:
            _ = f.write(convert(src))
        ok += 1
    print(f"converted {ok} icons -> {DST}")


if __name__ == "__main__":
    main()
