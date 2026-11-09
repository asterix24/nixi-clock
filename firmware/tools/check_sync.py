#!/usr/bin/env python3
"""Check that the flash map and the magic are the same everywhere.

They are repeated in the bootloader sources, in the linker scripts and in
the python tools: a mismatch builds fine but does not boot.
"""
import pathlib
import re
import sys

import mkimage
import mkuf2

ROOT = pathlib.Path(__file__).resolve().parent.parent


def rust_consts(path: str) -> dict:
    """Integer constants of a Rust file, evaluated in order."""
    env = {}
    text = (ROOT / path).read_text()
    for name, expr in re.findall(r"pub const (\w+): (?:usize|u32) = ([^;]+);", text):
        env[name] = eval(expr.replace("_", "") if expr.startswith("0x") else expr, {}, env)
    return env


def ld_region(path: str, region: str) -> tuple:
    """(origin, length) of a MEMORY region of a linker script."""
    text = re.sub(r"/\*.*?\*/", "", (ROOT / path).read_text(), flags=re.S)
    origin, length = re.search(rf"\b{region}\s*:\s*ORIGIN\s*=\s*(\S+),\s*LENGTH\s*=\s*([^\n]+)", text).groups()
    length = re.sub(r"(\d+)K", r"(\1*1024)", length)
    return int(origin, 0), eval(length)


def main() -> int:
    part = rust_consts("bootloader/src/partition.rs")
    head = rust_consts("bootloader/src/header.rs")
    xip = part["XIP_BASE"]
    boot2 = ld_region("bootloader/memory.x", "BOOT2")
    boot = ld_region("bootloader/memory.x", "FLASH")
    app = ld_region("app/memory.x", "FLASH")

    checks = {
        "magic (mkimage.py)": (mkimage.MAGIC, head["MAGIC"]),
        "header length (mkuf2.py)": (mkuf2.HEADER_LEN, head["HEADER_LEN"]),
        "app max size (mkimage.py)": (mkimage.APP_MAX_SIZE, part["APP_MAX_SIZE"]),
        "bootloader size (mkuf2.py)": (mkuf2.BOOT_SIZE, part["BOOT_SIZE"]),
        "header offset (mkuf2.py)": (mkuf2.HEADER_OFFSET, part["HEADER_OFFSET"]),
        "app offset (mkuf2.py)": (mkuf2.APP_OFFSET, part["APP_OFFSET"]),
        "bootloader start (bootloader/memory.x)": (boot2[0], xip),
        "bootloader end (bootloader/memory.x)": (boot[0] + boot[1], xip + part["BOOT_SIZE"]),
        "app start (app/memory.x)": (app[0], xip + part["APP_OFFSET"]),
        "app size (app/memory.x)": (app[1], part["APP_MAX_SIZE"]),
    }
    bad = [f"{name}: {got:#x}, expected {want:#x}" for name, (got, want) in checks.items() if got != want]
    for line in bad:
        print(f"layout mismatch, {line}", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
