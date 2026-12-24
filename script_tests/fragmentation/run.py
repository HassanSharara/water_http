#!/usr/bin/env python3
"""
Aggressive HTTP/1.1 framing, fragmentation, header-casing, and body-boundary
stress suite targeting a generic path (default: /).
"""

import argparse
import concurrent.futures
import os
import random
import socket
import sys
import time
from dataclasses import dataclass
from typing import Callable, Iterator, List, Optional, Sequence, Tuple


@dataclass
class CaseResult:
    name: str
    passed: bool
    detail: str = ""
    wire_preview: str = ""


def _find_header_end(buf: bytearray, start: int = 0) -> int:
    idx = buf.find(b"\r\n\r\n", start)
    return idx


def _parse_single_response(raw: bytes) -> Tuple[int, dict, bytes, int]:
    """Parse one HTTP/1.1 response; returns (status, headers, body, consumed_bytes)."""
    if not raw:
        return -1, {}, b"", 0

    hdr_end = raw.find(b"\r\n\r\n")
    if hdr_end == -1:
        return -2, {}, raw, 0

    head = raw[:hdr_end]
    body_part = raw[hdr_end + 4 :]
    lines = head.split(b"\r\n")
    status_line = lines[0].decode("latin1", errors="replace")
    parts = status_line.split(" ", 2)
    try:
        status = int(parts[1])
    except (IndexError, ValueError):
        return -3, {}, raw, len(raw)

    headers = {}
    for line in lines[1:]:
        if b":" in line:
            k, v = line.split(b":", 1)
            key = k.strip().lower().decode("latin1", errors="replace")
            val = v.strip().decode("latin1", errors="replace")
            headers[key] = f"{headers[key]}, {val}" if key in headers else val

    te = headers.get("transfer-encoding", "").lower()
    if "chunked" in te:
        out = bytearray()
        buf = body_part
        pos = 0
        while True:
            crlf = buf.find(b"\r\n", pos)
            if crlf == -1:
                return status, headers, bytes(out), -1
            size_hex = buf[pos:crlf].split(b";", 1)[0].strip()
            try:
                chunk_len = int(size_hex, 16)
            except ValueError:
                return status, headers, bytes(out), len(raw)
            pos = crlf + 2
            if chunk_len == 0:
                trailer_end = buf.find(b"\r\n", pos)
                if trailer_end == -1:
                    return status, headers, bytes(out), -1
                consumed = hdr_end + 4 + trailer_end + 2
                return status, headers, bytes(out), consumed
            if pos + chunk_len + 2 > len(buf):
                return status, headers, bytes(out), -1
            out.extend(buf[pos : pos + chunk_len])
            pos += chunk_len + 2

    if "content-length" in headers:
        try:
            cl = int(headers["content-length"].split(",", 1)[0].strip())
            if len(body_part) < cl:
                return status, headers, body_part, -1
            return status, headers, body_part[:cl], hdr_end + 4 + cl
        except ValueError:
            pass

    if status in (204, 304):
        return status, headers, b"", hdr_end + 4

    return status, headers, body_part, -1


def parse_h1_response(raw: bytes) -> Tuple[int, dict, bytes]:
    status, headers, body, _ = _parse_single_response(raw)
    return status, headers, body


def count_complete_responses(raw: bytes) -> int:
    count = 0
    pos = 0
    while pos < len(raw):
        status, headers, _, consumed = _parse_single_response(raw[pos:])
        if status < 0 or consumed <= 0:
            break
        count += 1
        pos += consumed
        if headers.get("connection", "").lower().find("close") != -1:
            break
    return count


def recv_until_complete(
        sock: socket.socket,
        timeout: float = 2.0,
        expected_responses: int = 1,
) -> Tuple[bytes, Optional[str]]:
    sock.settimeout(timeout)
    chunks = bytearray()

    while True:
        try:
            data = sock.recv(65536)
        except socket.timeout:
            if count_complete_responses(bytes(chunks)) >= expected_responses:
                return bytes(chunks), None
            return bytes(chunks), "timeout"
        except OSError as exc:
            return bytes(chunks), f"os_error:{exc}"

        if not data:
            break
        chunks.extend(data)

        raw = bytes(chunks)
        done = 0
        pos = 0
        saw_close = False
        while pos < len(raw):
            status, headers, _, consumed = _parse_single_response(raw[pos:])
            if status < 0 or consumed <= 0:
                break
            done += 1
            pos += consumed
            if "close" in headers.get("connection", "").lower():
                saw_close = True
                break

        if saw_close or done >= expected_responses:
            break

    return bytes(chunks), None


def send_fragments(
        host: str,
        port: int,
        fragments: Sequence[Tuple[bytes, float]],
        timeout: float = 2.0,
        shutdown_wr: bool = False,
        expected_responses: int = 1,
) -> Tuple[int, dict, bytes, Optional[str], bytes]:
    try:
        with socket.create_connection((host, port), timeout=timeout) as sock:
            for payload, delay in fragments:
                if payload:
                    sock.sendall(payload)
                if delay > 0:
                    time.sleep(delay)
            if shutdown_wr:
                try:
                    sock.shutdown(socket.SHUT_WR)
                except OSError:
                    pass
            raw, err = recv_until_complete(sock, timeout=timeout, expected_responses=expected_responses)
    except OSError as exc:
        return -1, {}, b"", f"connect/send_error:{exc}", b""

    if err and not raw:
        return -1, {}, b"", err, b""
    status, headers, body = parse_h1_response(raw)
    return status, headers, body, err, raw


def split_at_offsets(
        data: bytes,
        offsets: Sequence[int],
        delay: float = 0.002,
) -> Iterator[Tuple[int, List[Tuple[bytes, float]]]]:
    for off in offsets:
        yield off, [(data[:off], delay), (data[off:], 0.0)]


def build_cases(
        host: str,
        path: str,
        seed: int,
        verify_echo: bool,
) -> List[Tuple[str, List[Tuple[bytes, float]], bool, int, Callable[[int, dict, bytes, bytes], Tuple[bool, str]]]]:
    rng = random.Random(seed)
    cases = []

    def ok_2xx(status: int, headers: dict, body: bytes, raw: bytes) -> Tuple[bool, str]:
        if 200 <= status < 300:
            return True, f"status={status} len={len(body)}"
        return False, f"unexpected status={status} body={body[:120]!r}"

    def echo_check(expected: bytes) -> Callable[[int, dict, bytes, bytes], Tuple[bool, str]]:
        def _check(status: int, headers: dict, body: bytes, raw: bytes) -> Tuple[bool, str]:
            if status != 200:
                return False, f"status={status} body={body[:120]!r}"
            if body != expected:
                return False, (
                    f"body mismatch: expected {len(expected)}B {expected[:40]!r}, "
                    f"got {len(body)}B {body[:40]!r}"
                )
            return True, "exact echo match"

        return _check

    body_checker = echo_check if verify_echo else (lambda _expected: ok_2xx)

    body_sample = b'{"hello":"world","n":42}'
    for name, cl_hdr, ct_hdr, conn_hdr in [
        ("lower-case headers", b"content-length", b"content-type", b"connection"),
        ("UPPER-CASE headers", b"CONTENT-LENGTH", b"CONTENT-TYPE", b"CONNECTION"),
        ("MiXeD-CaSe headers", b"cOnTeNt-LeNgTh", b"cOnTeNt-TyPe", b"cOnNeCtIoN"),
    ]:
        head = (
                f"POST {path} HTTP/1.1\r\n".encode()
                + f"Host: {host}\r\n".encode()
                + ct_hdr
                + b": application/json\r\n"
                + cl_hdr
                + f": {len(body_sample)}\r\n".encode()
                + conn_hdr
                + b": close\r\n\r\n"
        )
        cases.append((
            f"post_split_headers_body [{name}]",
            [(head, 0.05), (body_sample, 0.0)],
            False,
            1,
            body_checker(body_sample),
        ))

    head_cl = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Content-Type: application/octet-stream\r\n"
        f"Content-Length: {len(body_sample)}\r\n"
        f"Connection: close\r\n\r\n"
    ).encode()
    frags_1b = [(head_cl, 0.03)] + [(bytes([b]), 0.002) for b in body_sample]
    cases.append(("post_1byte_body_fragments", frags_1b, False, 1, body_checker(body_sample)))

    head_shutdown = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Content-Length: {len(body_sample)}\r\n"
        f"Connection: close\r\n\r\n"
    ).encode()
    cases.append((
        "post_delayed_body_shutdown_wr",
        [(head_shutdown, 0.05), (body_sample, 0.0)],
        True,
        1,
        body_checker(body_sample),
    ))

    head_zero = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Content-Length: 0\r\n"
        f"Connection: close\r\n\r\n"
    ).encode()
    cases.append((
        "post_zero_cl_split_end",
        [(head_zero[:-2], 0.03), (head_zero[-2:], 0.0)],
        False,
        1,
        body_checker(b""),
    ))

    chunked_parts = [(7, b"hello, "), (6, b"world!")]
    chunked_raw = b"".join(f"{len(p):x}\r\n".encode() + p + b"\r\n" for _, p in chunked_parts) + b"0\r\n\r\n"
    chunked_expected = b"".join(p for _, p in chunked_parts)
    for te_name, te_hdr in [
        ("Transfer-Encoding: chunked", b"Transfer-Encoding: chunked"),
        ("transfer-encoding: CHUNKED", b"transfer-encoding: CHUNKED"),
    ]:
        head_chk = (
                f"POST {path} HTTP/1.1\r\n".encode()
                + f"Host: {host}\r\n".encode()
                + te_hdr
                + b"\r\n"
                + b"Connection: close\r\n\r\n"
        )
        cases.append((
            f"chunked_split_body [{te_name}]",
            [(head_chk, 0.04), (chunked_raw[:11], 0.03), (chunked_raw[11:], 0.0)],
            False,
            1,
            body_checker(chunked_expected),
        ))
        cases.append((
            f"chunked_1byte_tail [{te_name}]",
            [(head_chk + chunked_raw[:-5], 0.03)] + [(bytes([b]), 0.002) for b in chunked_raw[-5:]],
            False,
            1,
            body_checker(chunked_expected),
        ))

    ext_body = b"abcde"
    ext_req = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Transfer-Encoding: chunked\r\n"
        f"Connection: close\r\n\r\n"
        f"5;ext=1\r\n{ext_body.decode()}\r\n0\r\n\r\n"
    ).encode()
    cases.append((
        "chunked_with_extension",
        [(ext_req[:90], 0.03), (ext_req[90:], 0.0)],
        False,
        1,
        body_checker(ext_body),
    ))

    rand_body = os.urandom(4096)
    rand_req = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Content-Type: application/octet-stream\r\n"
        f"Content-Length: {len(rand_body)}\r\n"
        f"Connection: close\r\n\r\n"
    ).encode()
    split_pt = rng.randint(1, len(rand_body) - 1)
    cases.append((
        "post_4kb_random_split",
        [(rand_req, 0.03), (rand_body[:split_pt], 0.03), (rand_body[split_pt:], 0.0)],
        False,
        1,
        body_checker(rand_body),
    ))

    pipe = (
        f"GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n"
        f"POST {path} HTTP/1.1\r\nHost: {host}\r\ncontent-length: 4\r\n\r\nping"
        f"GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    ).encode()
    mid = len(pipe) // 2

    def pipe_check(status: int, headers: dict, body: bytes, raw: bytes) -> Tuple[bool, str]:
        n_resp = count_complete_responses(raw)
        if not (200 <= status < 300):
            return False, f"unexpected status={status} responses={n_resp}"
        if n_resp < 3:
            return False, f"expected 3 pipelined responses, got {n_resp}"
        return True, f"responses={n_resp} final_status={status}"

    cases.append(("pipelined_keepalive_split", [(pipe[:mid], 0.03), (pipe[mid:], 0.0)], False, 3, pipe_check))

    smuggle = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"Content-Length: 5\r\n"
        f"Transfer-Encoding: chunked\r\n"
        f"Connection: close\r\n\r\n"
        f"0\r\n\r\n"
    ).encode()
    cases.append((
        "conflicting_cl_and_te_no_hang",
        [(smuggle[:-5], 0.03), (smuggle[-5:], 0.0)],
        False,
        1,
        lambda st, h, b, r: (st in (400, 411, 413, 422, 501), f"status={st} (expected 4xx/501 rejection)"),
    ))

    return cases


def run_exhaustive_offsets(
        host: str,
        port: int,
        path: str,
        timeout: float,
        max_cases: int,
        delay: float,
) -> List[CaseResult]:
    shapes = [
        ("GET_minimal", f"GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n".encode()),
        ("GET_lower", f"GET {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n".encode()),
        (
            "POST_cl_lower",
            f"POST {path} HTTP/1.1\r\nhost: {host}\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc".encode(),
        ),
        (
            "POST_chunked",
            (
                f"POST {path} HTTP/1.1\r\nHost: {host}\r\nTransfer-Encoding: chunked\r\n"
                f"Connection: close\r\n\r\n3\r\nabc\r\n0\r\n\r\n"
            ).encode(),
        ),
    ]
    results: List[CaseResult] = []
    for label, req in shapes:
        failures: List[str] = []
        offsets = list(range(1, len(req)))
        if max_cases and len(offsets) > max_cases:
            step = max(1, len(offsets) // max_cases)
            offsets = offsets[::step]
        for off, frags in split_at_offsets(req, offsets, delay=delay):
            status, _, _, err, _ = send_fragments(host, port, frags, timeout=timeout)
            if err or not (200 <= status < 500):
                ctx_left = req[max(0, off - 12) : off].replace(b"\r", b"\\r").replace(b"\n", b"\\n")
                ctx_right = req[off : min(len(req), off + 12)].replace(b"\r", b"\\r").replace(b"\n", b"\\n")
                failures.append(f"off={off} status={status} err={err} [{ctx_left!r} | {ctx_right!r}]")
        if failures:
            results.append(CaseResult(
                name=f"exhaustive_frag [{label}]",
                passed=False,
                detail=f"{len(failures)}/{len(offsets)} offsets failed; first: {failures[0]}",
            ))
        else:
            results.append(CaseResult(
                name=f"exhaustive_frag [{label}]",
                passed=True,
                detail=f"{len(offsets)}/{len(offsets)} offsets ok",
            ))
    return results


def run_concurrency_storm(
        host: str,
        port: int,
        path: str,
        workers: int,
        requests_per_worker: int,
        timeout: float,
        delay: float,
) -> CaseResult:
    body = b'{"storm":true}'
    req = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}\r\n"
        f"content-length: {len(body)}\r\n"
        f"Connection: close\r\n\r\n"
    ).encode()

    def _one(_: int) -> Tuple[bool, str]:
        frags = [(req, delay), (body, 0.0)]
        status, _, _, err, _ = send_fragments(host, port, frags, timeout=timeout)
        if err or not (200 <= status < 300):
            return False, f"status={status} err={err}"
        return True, "ok"

    total = workers * requests_per_worker
    failures = 0
    errors: List[str] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
        futs = [pool.submit(_one, i) for i in range(total)]
        for f in concurrent.futures.as_completed(futs):
            ok, msg = f.result()
            if not ok:
                failures += 1
                if len(errors) < 5:
                    errors.append(msg)

    if failures:
        return CaseResult("concurrency_storm", False, f"{failures}/{total} failed: {errors}")
    return CaseResult("concurrency_storm", True, f"{total}/{total} succeeded")


def main() -> int:
    parser = argparse.ArgumentParser(description="HTTP/1.1 framing & fragmentation torture suite")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8084)
    parser.add_argument("--path", default="/")
    parser.add_argument("--timeout", type=float, default=2.0)
    parser.add_argument("--delay", type=float, default=0.02, help="Inter-fragment sleep in seconds")
    parser.add_argument("--seed", type=int, default=1337)
    parser.add_argument("--max-frag-offsets", type=int, default=200, help="0 for every single byte offset")
    parser.add_argument("--workers", type=int, default=32)
    parser.add_argument("--storm-iters", type=int, default=10)
    parser.add_argument("--verify-echo", action="store_true", help="Assert exact byte-for-byte body echo on 200")
    args = parser.parse_args()

    results: List[CaseResult] = []

    for name, frags, shutdown_wr, expected_resp, checker in build_cases(
            args.host, args.path, args.seed, args.verify_echo
    ):
        status, headers, body, err, raw = send_fragments(
            args.host,
            args.port,
            frags,
            timeout=args.timeout,
            shutdown_wr=shutdown_wr,
            expected_responses=expected_resp,
        )
        if err and not (name.startswith("conflicting_") and status in (400, 411, 413, 422, 501)):
            results.append(CaseResult(name, False, f"err={err} status={status}", raw[:200].decode("latin1", "replace")))
            continue
        ok, detail = checker(status, headers, body, raw)
        results.append(CaseResult(name, ok, detail, raw[:200].decode("latin1", "replace")))

    results.extend(
        run_exhaustive_offsets(
            args.host,
            args.port,
            args.path,
            args.timeout,
            args.max_frag_offsets,
            args.delay,
        )
    )
    results.append(
        run_concurrency_storm(
            args.host,
            args.port,
            args.path,
            args.workers,
            args.storm_iters,
            args.timeout,
            args.delay,
        )
    )

    passed = sum(1 for r in results if r.passed)
    for r in results:
        tag = "PASS" if r.passed else "FAIL"
        print(f"[{tag}] {r.name}: {r.detail}")
        if not r.passed and r.wire_preview:
            print(f"       wire: {r.wire_preview!r}")

    print(f"\nSummary: {passed}/{len(results)} passed")
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    sys.exit(main())