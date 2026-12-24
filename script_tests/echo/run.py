#!/usr/bin/env python3
"""Send /echo requests over plain TCP and report what comes back."""
import os
import socket

HOST = "127.0.0.1"
PORT = 8080
SIZES = [10_240, 65_536, 81_920, 102_400]


def run(size, chunked):
    body = os.urandom(size)
    head = f"POST /echo HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/octet-stream\r\n"
    if chunked:
        head += "Transfer-Encoding: chunked\r\n\r\n"
        parts = [body[i:i + 4096] for i in range(0, size, 4096)]
        payload = b"".join(b"%x\r\n%s\r\n" % (len(p), p) for p in parts) + b"0\r\n\r\n"
    else:
        head += f"Content-Length: {size}\r\n\r\n"
        payload = body

    data, end = b"", "server went quiet (timeout)"
    sock = socket.create_connection((HOST, PORT), timeout=5)
    try:
        sock.sendall(head.encode() + payload)

        while True:
            block = sock.recv(65536)
            if not block:
                end = "server closed the connection"
                break
            data += block
            # stop as soon as the whole response has arrived
            h, sep, rest = data.partition(b"\r\n\r\n")
            if sep and b"content-length:" in h.lower():
                length = int(h.lower().split(b"content-length:")[1].split(b"\r\n")[0])
                if len(rest) >= length:
                    end = "complete"
                    break
    except OSError as e:
        end = f"error: {e}"
    finally:
        sock.close()

    headers, _, got = data.partition(b"\r\n\r\n")
    ok = got == body
    print(f"  size={size:>7} chunked={chunked!s:5} -> {'PASS' if ok else 'FAIL'}"
          f"  body={len(got)}  headers={len(headers) + 4 if headers else 0}"
          f"  total={len(data)}  ({end})")
    if not ok:
        print("    response headers:", headers.decode(errors="replace").split("\r\n"))
        diff = next((i for i, (a, b) in enumerate(zip(body, got)) if a != b), None)
        print("    first wrong byte at:", diff if diff is not None else "none (only truncated)")


print(f"[plain TCP :{PORT}]")
for size in SIZES:
    for chunked in (False, True):
        try:
            run(size, chunked)
        except OSError as e:
            print(f"  size={size} chunked={chunked} -> cannot connect: {e}")