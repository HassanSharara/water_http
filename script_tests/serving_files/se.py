#!/usr/bin/env python3
"""Test file serving (full, range, encoded). Standard library only (HTTP/1.1).

Usage:
  python3 test_file_serving.py
  python3 test_file_serving.py http://localhost:8084/v5 --file path/to/served_file
"""
import argparse
import gzip
import http.client
import zlib
from urllib.parse import urlsplit

parser = argparse.ArgumentParser()
parser.add_argument("url", nargs="?", default="http://localhost:8084/v5")
parser.add_argument("--file", help="local copy of the served file, to compare bytes")
args = parser.parse_args()
url = urlsplit(args.url)
path = (url.path or "/") + (f"?{url.query}" if url.query else "")
passed = failed = 0


def connect():
    return http.client.HTTPConnection(url.hostname, url.port or 80, timeout=5)


def request(headers=None, conn=None):
    own = conn is None
    conn = conn or connect()
    try:
        conn.request("GET", path, headers=headers or {})
        res = conn.getresponse()
        body = res.read()
        names = [k.lower() for k, _ in res.getheaders()]
        dup = sorted({n for n in names if names.count(n) > 1})
        if dup:
            print(f"   warning: duplicated headers {dup}")
        return res.status, {k.lower(): v for k, v in res.getheaders()}, body
    finally:
        if own:
            conn.close()


def check(name, problems):
    global passed, failed
    if problems:
        failed += 1
        print(f"FAIL  {name}")
        for p in problems:
            print(f"      {p}")
    else:
        passed += 1
        print(f"PASS  {name}")


def run(name, func):
    try:
        check(name, func())
    except Exception as e:  # timeout, broken response, short body...
        check(name, [f"{type(e).__name__}: {e}"])


def compare(problems, label, got, want):
    if got != want:
        problems.append(f"{label}: expected {want!r}, got {got!r}")


# ---------- baseline ----------
try:
    status, headers, baseline = request()
except OSError as e:
    raise SystemExit(f"Cannot reach {args.url}: {e}")
if args.file:
    with open(args.file, "rb") as f:
        expected = f.read()
else:
    expected = baseline
size = len(expected)
print(f"File size: {size} bytes\nHeaders: {headers}\n")
if size < 12:
    raise SystemExit("The served file must be at least 12 bytes for these tests.")


# ---------- without range ----------
def full():
    status, h, body = request()
    p = []
    compare(p, "status", status, 200)
    compare(p, "body", body, expected)
    compare(p, "Content-Length", h.get("content-length"), str(size))
    compare(p, "Content-Range", h.get("content-range"), None)
    if "content-type" not in h:
        p.append("Content-Type is missing")
    return p


run("full file", full)


# ---------- with range (HTTP standard: both ends are inclusive) ----------
def ranged(header, start, end):
    def test():
        status, h, body = request({"Range": header})
        want = expected[start:end + 1]
        p = []
        allowed = (200, 206) if len(want) == size else (206,)
        if status not in allowed:
            p.append(f"status: expected {allowed}, got {status}")
        compare(p, "body", body, want)
        compare(p, "Content-Length", h.get("content-length"), str(len(want)))
        if status == 206:
            compare(p, "Content-Range", h.get("content-range"),
                    f"bytes {start}-{end}/{size}")
        return p

    run(f"range {header}", test)


last = size - 1
ranged("bytes=0-9", 0, 9)                      # first 10 bytes
ranged("bytes=5-11", 5, 11)                    # middle
ranged("bytes=10-", 10, last)                  # open end
ranged("bytes=-5", size - 5, last)             # last 5 bytes
ranged(f"bytes=0-{last}", 0, last)             # whole file as a range
ranged(f"bytes=5-{size + 100}", 5, last)       # end past the file
ranged("bytes=0-0", 0, 0)                      # one byte


def unsatisfiable():
    status, _, _ = request({"Range": f"bytes={size + 10}-{size + 20}"})
    p = []
    compare(p, "status", status, 416)
    return p


run("range outside the file", unsatisfiable)


# ---------- encoding ----------
def decode(encoding, body):
    if encoding == "gzip":
        return gzip.decompress(body)
    if encoding == "deflate":
        try:
            return zlib.decompress(body)
        except zlib.error:
            return zlib.decompress(body, -zlib.MAX_WBITS)
    if encoding == "br":
        import brotli  # pip install brotli
        return brotli.decompress(body)
    if encoding == "zstd":
        import zstandard  # pip install zstandard
        return zstandard.ZstdDecompressor().decompressobj().decompress(body)
    if encoding in (None, "identity"):
        return body
    raise ValueError(f"unknown Content-Encoding {encoding}")


def encoded(accept):
    def test():
        status, h, body = request({"Accept-Encoding": accept})
        encoding = h.get("content-encoding")
        print(f"   {accept}: Content-Encoding={encoding}, {len(body)} bytes sent")
        p = []
        compare(p, "status", status, 200)
        compare(p, "Content-Length", h.get("content-length"), str(len(body)))
        if encoding not in (None, accept):
            p.append(f"server used {encoding}, client accepts only {accept}")
        compare(p, "decoded body", decode(encoding, body), expected)
        return p

    run(f"Accept-Encoding: {accept}", test)


for name in ("gzip", "deflate", "br", "zstd", "identity"):
    encoded(name)


def range_with_encoding():
    status, h, body = request({"Range": "bytes=0-9", "Accept-Encoding": "gzip"})
    p = []
    compare(p, "status", status, 206)
    compare(p, "Content-Encoding", h.get("content-encoding"), None)
    compare(p, "body", body, expected[:10])
    return p


run("range + Accept-Encoding", range_with_encoding)


# ---------- same connection (finds leftover bytes in the stream) ----------
def keep_alive():
    conn = connect()
    p = []
    try:
        for i, headers in enumerate(({}, {"Range": "bytes=0-9"}, {}), 1):
            status, _, body = request(headers, conn)
            want = expected[:10] if headers else expected
            compare(p, f"request {i} body", body, want)
    finally:
        conn.close()
    return p


run("3 requests on one connection", keep_alive)

print(f"\n{passed} passed, {failed} failed")
raise SystemExit(1 if failed else 0)