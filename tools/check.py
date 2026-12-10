#!/usr/bin/env python3
"""FerrisNav CI 门禁：对齐 nav-desktop tools/check.py 的轻量版。

用法：python tools/check.py [--no-warn]
检查项：
  1. cargo check --lib --tests（0 error）
  2. cargo test --lib（全绿，且 >= 135 个测试）
  3. cargo check 无 warning（--no-warn 跳过）
  4. 若设置 FERRISNAV_OBF，运行真实 OBF 帧回归
     （可选 FERRISNAV_OBF_LAT / FERRISNAV_OBF_LON / FERRISNAV_OBF_ZOOM）
"""
import argparse
import os
import re
import subprocess
import sys
from typing import cast

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MIN_TESTS = 135
FRAME_LAT = "22.1987"   # 澳门市中心，配合官方 Macao_asia.obf
FRAME_LON = "113.5439"
FRAME_ZOOM = "15"
MIN_FRAME_PIXELS = 1000


def run(cmd: list[str]) -> tuple[int, str]:
    print("+", " ".join(cmd), flush=True)
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    _ = sys.stdout.write(p.stdout)
    _ = sys.stderr.write(p.stderr)
    return p.returncode, p.stdout + p.stderr


def main() -> int:
    ap = argparse.ArgumentParser()
    _ = ap.add_argument("--no-warn", action="store_true", help="跳过 warning 门禁")
    args = ap.parse_args()
    no_warn = cast(bool, args.no_warn)
    fails: list[str] = []

    rc, out = run(["cargo", "check", "--lib", "--tests", "--message-format", "short"])
    if rc != 0:
        fails.append("cargo check 失败")
    if not no_warn and "warning:" in out:
        fails.append("存在编译告警")

    rc, out = run(["cargo", "test", "--lib"])
    if rc != 0:
        fails.append("cargo test 失败")
    m = re.search(r"test result: ok\. (\d+) passed; (\d+) failed", out)
    if not m:
        fails.append("未识别测试结果")
    else:
        passed, failed = int(m.group(1)), int(m.group(2))
        print(f"测试数 {passed} / 门禁下限 {MIN_TESTS}")
        if failed > 0:
            fails.append(f"{failed} 个测试失败")
        if passed < MIN_TESTS:
            fails.append(f"测试数 {passed} < {MIN_TESTS}")

    obf = os.environ.get("FERRISNAV_OBF")
    if obf:
        png = os.path.join(ROOT, "target", "check-obf-frame.png")
        lat = os.environ.get("FERRISNAV_OBF_LAT", FRAME_LAT)
        lon = os.environ.get("FERRISNAV_OBF_LON", FRAME_LON)
        zoom = os.environ.get("FERRISNAV_OBF_ZOOM", FRAME_ZOOM)
        rc, out = run([
            "cargo", "run", "--quiet", "--bin", "ferrisnav", "--",
            "probe-frame", obf, lat, lon, zoom, png, "480", "800",
        ])
        if rc != 0:
            fails.append("真实 OBF 帧探针执行失败")
        else:
            visible = re.search(r"visible=(\d+)", out)
            pixels = re.search(r"obf_pixels=(\d+)", out)
            if not visible or int(visible.group(1)) == 0:
                fails.append("真实 OBF 帧无视野内对象")
            if not pixels or int(pixels.group(1)) < MIN_FRAME_PIXELS:
                fails.append("真实 OBF 帧绘制像素过少")
            if visible and pixels:
                print(f"OBF 帧回归: visible={visible.group(1)} obf_pixels={pixels.group(1)}")
    else:
        print("OBF 帧回归: 跳过（未设置 FERRISNAV_OBF）")

    if fails:
        print("FAIL: " + "; ".join(fails))
        return 1
    print("PASS: 编译 / 告警 / 测试门禁全部通过")
    return 0


if __name__ == "__main__":
    sys.exit(main())
