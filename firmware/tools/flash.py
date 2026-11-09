#!/usr/bin/env python3
"""Send an application image to the bootloader via tftp.

The application is first asked to reset through its shell, then the write
request is repeated until the bootloader answers: it listens for only 2 s
before jumping to a valid fw, too short for a standard tftp client.
"""
import argparse
import socket
import struct
import sys
import time

OP_WRQ, OP_DATA, OP_ACK, OP_ERROR = 2, 3, 4, 5
BLOCK = 512


def reset_app(host: str, port: int) -> None:
    """Ask the application to reboot; it is not an error if it does not answer."""
    try:
        with socket.create_connection((host, port), timeout=3) as s:
            s.sendall(b"reset\n")
            time.sleep(0.2)
        print("application reset requested")
    except OSError:
        print("application shell not reachable: assuming the board is in boot")


def wait_ack(sock: socket.socket, block: int, timeout: float) -> bool:
    """Wait for the ACK of `block`; older ACKs are ignored."""
    deadline = time.monotonic() + timeout
    while (left := deadline - time.monotonic()) > 0:
        sock.settimeout(left)
        try:
            pkt, _ = sock.recvfrom(1024)
        except (socket.timeout, ConnectionError):
            # ConnectionError: ICMP port unreachable while the board reboots
            time.sleep(0.05)
            continue
        if len(pkt) < 4:
            continue
        op, arg = struct.unpack(">HH", pkt[:4])
        if op == OP_ERROR:
            raise RuntimeError(pkt[4:].split(b"\0")[0].decode(errors="replace"))
        if op == OP_ACK and arg == block:
            return True
    return False


def send(sock, packet: bytes, block: int, interval: float, total: float) -> None:
    """Send `packet` again every `interval` seconds until it is acknowledged."""
    deadline = time.monotonic() + total
    while time.monotonic() < deadline:
        sock.send(packet)
        if wait_ack(sock, block, interval):
            return
    raise RuntimeError(f"no answer for block {block}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("host")
    ap.add_argument("image")
    ap.add_argument("--no-reset", action="store_true", help="the board is already in boot")
    ap.add_argument("--wait", type=float, default=60, help="seconds to wait for the bootloader")
    ap.add_argument("--port", type=int, default=69, help="tftp port")
    ap.add_argument("--shell-port", type=int, default=20000, help="application shell port")
    args = ap.parse_args()

    image = open(args.image, "rb").read()
    if not args.no_reset:
        reset_app(args.host, args.shell_port)

    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.connect((args.host, args.port))
    try:
        print("waiting for the bootloader...")
        send(sock, struct.pack(">H", OP_WRQ) + b"nixi-clock.img\0octet\0", 0, 0.3, args.wait)
        # A final block shorter than 512 bytes (even empty) ends the transfer.
        blocks = [image[i:i + BLOCK] for i in range(0, len(image) + 1, BLOCK)]
        for n, data in enumerate(blocks, start=1):
            # Long timeout: the flash erase and the final md5 delay the ACK.
            send(sock, struct.pack(">HH", OP_DATA, n & 0xFFFF) + data, n & 0xFFFF, 2, 10)
            print(f"\r{min(n * BLOCK, len(image))}/{len(image)} bytes", end="", flush=True)
        print("\nfw accepted")
    except RuntimeError as e:
        print(f"\nupdate failed: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
