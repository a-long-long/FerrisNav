#!/usr/bin/env python3
"""FerrisNav CI 门禁：对齐 nav-desktop tools/check.py 的轻量版。

用法：python tools/check.py [--no-warn]
检查项：
  1. cargo check --lib --tests（0 error）
  2. cargo test --lib（全绿，且 >= 135 个测试）
  3. cargo check 无 warning（--no-warn 跳过）
"""
import argparse
import re
import subprocess
import sys
from typing import cast

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MIN_TESTS = 135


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

    if fails:
        print("FAIL: " + "; ".join(fails))
        return 1
    print("PASS: 编译 / 告警 / 测试门禁全部通过")
    return 0


if __name__ == "__main__":
    sys.exit(main())
