#!/usr/bin/env python3
"""Prepend the bootloader header to a raw application binary.

Header (24 bytes, little-endian): magic (4) | md5 of the fw (16) | fw length (4).
Keep MAGIC and the layout in sync with bootloader/src/header.rs.
"""
import hashlib
import struct
import sys

MAGIC = 0x4958494E  # provisional, same as bootloader/src/header.rs
APP_MAX_SIZE = 2 * 1024 * 1024 - 512 * 1024 - 4096  # see bootloader/src/partition.rs


def main() -> int:
    if len(sys.argv) != 3:
        print(f"usage: {sys.argv[0]} <app.bin> <image.bin>", file=sys.stderr)
        return 2
    fw = open(sys.argv[1], "rb").read()
    if not fw or len(fw) > APP_MAX_SIZE:
        print(f"invalid fw size: {len(fw)} (max {APP_MAX_SIZE})", file=sys.stderr)
        return 1
    header = struct.pack("<I16sI", MAGIC, hashlib.md5(fw).digest(), len(fw))
    with open(sys.argv[2], "wb") as f:
        f.write(header + fw)
    print(f"{sys.argv[2]}: fw {len(fw)} bytes, md5 {hashlib.md5(fw).hexdigest()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
