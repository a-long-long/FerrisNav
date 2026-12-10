#!/usr/bin/env python3
"""把官方 OsmAnd 世界底图 OBF 暂存到 res/world/World_basemap.obf。

该 OBF 体积约 490 MB，不入库；发布前由打包流程运行本脚本，
把 F:/net.osmand.plus/files/World_basemap.obf（或 --source 指定文件）
原子复制到随包资源目录。可用 --check-only 核对是否已暂存。
"""
import argparse
import hashlib
import os
import shutil
import sys
from pathlib import Path
from typing import cast

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_SOURCE = Path("F:/net.osmand.plus/files/World_basemap.obf")
DEFAULT_DEST = ROOT / "res" / "world" / "World_basemap.obf"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(1024 * 1024)
            if not chunk:
                break
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser()
    _ = parser.add_argument("--source", default=str(DEFAULT_SOURCE))
    _ = parser.add_argument("--dest", default=str(DEFAULT_DEST))
    _ = parser.add_argument("--force", action="store_true", help="即使目标已存在也重新复制")
    _ = parser.add_argument("--check-only", action="store_true", help="只检查目标是否已暂存")
    args = parser.parse_args()

    source = Path(cast(str, args.source))
    dest = Path(cast(str, args.dest))
    force = cast(bool, args.force)
    check_only = cast(bool, args.check_only)
    if not source.is_file():
        print(f"错误：官方世界底图不存在：{source}", file=sys.stderr)
        return 2

    if dest.is_file() and not force:
        source_size = source.stat().st_size
        dest_size = dest.stat().st_size
        print(f"已暂存：{dest} ({dest_size} bytes)")
        if source_size == dest_size and sha256(source) == sha256(dest):
            print("校验：与官方源文件一致")
            return 0
        print("警告：目标与源文件不同；如需覆盖请加 --force", file=sys.stderr)
        return 1 if check_only else 0

    if check_only:
        print(f"未暂存：{dest}", file=sys.stderr)
        return 1

    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(dest.name + ".part")
    _ = shutil.copy2(source, tmp)
    os.replace(tmp, dest)
    print(f"已暂存官方世界底图：{source} -> {dest}")
    print(f"大小：{dest.stat().st_size} bytes")
    print(f"SHA-256：{sha256(dest)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
