#!/usr/bin/env python3
"""
Light single-connection HTTP/1.1 framing & fragmentation sanity check.

Tests one connection at a time against a single path (default: /) for:
  - Split headers vs. delayed body (Content-Length, lower-case content-length)
  - Split CRLF (\\r in fragment 1, \\n in fragment 2)
  - Chunked transfer encoding split across chunks

Usage:
  python3 h1_light_check.py --host 127.0.0.1 --port 8084 --path /
"""

import argparse
import socket
import time


def send_one(host: str, port: int, parts: list[tuple[bytes, float]], timeout: float) -> tuple[str, bytes]:
    with socket.create_connection((host, port), timeout=timeout) as sock:
        sock.settimeout(timeout)
        for data, delay in parts:
            if data:
                sock.sendall(data)
            if delay > 0:
                time.sleep(delay)
        chunks = bytearray()
        while True:
            try:
                buf = sock.recv(4096)
            except socket.timeout:
                return "TIMEOUT", bytes(chunks)
            if not buf:
                break
            chunks.extend(buf)
            if b"\r\n\r\n" in chunks:
                # For quick light checks, read any immediately trailing body bytes if present.
                sock.settimeout(0.05)
                try:
                    while True:
                        extra = sock.recv(4096)
                        if not extra:
                            break
                        chunks.extend(extra)
                except socket.timeout:
                    pass
                break
    return "OK", bytes(chunks)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8084)
    parser.add_argument("--path", default="/")
    parser.add_argument("--timeout", type=float, default=2.0)
    parser.add_argument("--delay", type=float, default=0.05)
    args = parser.parse_args()

    body = b"20"
    cases = [
        (
            "POST Content-Length split headers/body",
            [
                (
                    f"POST {args.path} HTTP/1.1\r\nHost: {args.host}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n".encode(),
                    args.delay,
                ),
                (body, 0.0),
            ],
        ),
        (
            "POST lower-case content-length split headers/body",
            [
                (
                    f"POST {args.path} HTTP/1.1\r\nhost: {args.host}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n".encode(),
                    args.delay,
                ),
                (body, 0.0),
            ],
        ),
        (
            "GET split CRLF (\\r | \\n)",
            [
                (f"GET {args.path} HTTP/1.1\r".encode(), args.delay),
                (f"\nHost: {args.host}\r\nConnection: close\r\n\r\n".encode(), 0.0),
            ],
        ),
        (
            "POST chunked split",
            [
                (
                    f"POST {args.path} HTTP/1.1\r\nHost: {args.host}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".encode(),
                    args.delay,
                ),
                (b"2\r\n20\r\n", args.delay),
                (b"0\r\n\r\n", 0.0),
            ],
        ),
    ]

    failures = 0
    for name, parts in cases:
        state, raw = send_one(args.host, args.port, parts, args.timeout)
        ok = state == "OK" and raw.startswith(b"HTTP/1.1 ")
        if not ok:
            failures += 1
        print(f"[{'PASS' if ok else 'FAIL'}] {name} -> {state} {raw[:120]!r}")

    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())