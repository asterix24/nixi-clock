#!/usr/bin/env python3
"""Build a complete UF2 (bootloader + application header + application).

Inputs are the raw bootloader binary (BOOT2 included, linked at the start of
the flash) and the application image made by mkimage.py (header + fw).
Only the used flash pages are emitted, so the gaps between partitions are
left untouched by the RP2040 boot ROM.

Keep the flash map in sync with bootloader/src/partition.rs.
"""
import struct
import sys

from mkimage import APP_MAX_SIZE, MAGIC

XIP_BASE = 0x10000000
BOOT_SIZE = 512 * 1024
HEADER_OFFSET = BOOT_SIZE
APP_OFFSET = HEADER_OFFSET + 4096
HEADER_LEN = 24
PAGE = 256

UF2_MAGIC_START0 = 0x0A324655
UF2_MAGIC_START1 = 0x9E5D5157
UF2_MAGIC_END = 0x0AB16F30
UF2_FLAG_FAMILY_ID = 0x00002000
RP2040_FAMILY_ID = 0xE48BFF56


def pages(offset: int, data: bytes):
    """Split a partition into (flash address, 256 byte page) pairs, 0xFF padded."""
    for i in range(0, len(data), PAGE):
        yield XIP_BASE + offset + i, data[i:i + PAGE].ljust(PAGE, b"\xff")


def main() -> int:
    if len(sys.argv) != 4:
        print(f"usage: {sys.argv[0]} <bootloader.bin> <image.img> <out.uf2>", file=sys.stderr)
        return 2
    boot = open(sys.argv[1], "rb").read()
    image = open(sys.argv[2], "rb").read()

    if not boot or len(boot) > BOOT_SIZE:
        print(f"invalid bootloader size: {len(boot)} (max {BOOT_SIZE})", file=sys.stderr)
        return 1
    if len(image) <= HEADER_LEN:
        print(f"invalid image size: {len(image)}", file=sys.stderr)
        return 1
    header, fw = image[:HEADER_LEN], image[HEADER_LEN:]
    magic, _md5, fw_len = struct.unpack("<I16sI", header)
    if magic != MAGIC or fw_len != len(fw) or fw_len > APP_MAX_SIZE:
        print("invalid image header: build it with mkimage.py", file=sys.stderr)
        return 1

    blocks = [
        *pages(0, boot),
        *pages(HEADER_OFFSET, header),
        *pages(APP_OFFSET, fw),
    ]
    with open(sys.argv[3], "wb") as f:
        for n, (addr, payload) in enumerate(blocks):
            f.write(struct.pack(
                "<8I476sI",
                UF2_MAGIC_START0, UF2_MAGIC_START1, UF2_FLAG_FAMILY_ID,
                addr, PAGE, n, len(blocks), RP2040_FAMILY_ID,
                payload, UF2_MAGIC_END,
            ))
    print(f"{sys.argv[3]}: bootloader {len(boot)} bytes, fw {len(fw)} bytes, {len(blocks)} blocks")
    return 0


if __name__ == "__main__":
    sys.exit(main())
