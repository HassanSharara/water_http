#!/usr/bin/env python3
import argparse
import concurrent.futures
import http.client
import socket
import time


def request(host, port, method, path, body=None, headers=None, timeout=10):
    connection = http.client.HTTPConnection(host, port, timeout=timeout)
    try:
        connection.request(method, path, body=body, headers=headers or {})
        response = connection.getresponse()
        result = response.status, response.read()
        response.close()
        return result
    finally:
        connection.close()


def expect_response(name, host, port, method, path, expected_status, expected_body,
                    body=None, headers=None, timeout=10):
    status, response_body = request(
        host, port, method, path, body=body, headers=headers, timeout=timeout
    )
    if status != expected_status:
        raise AssertionError(f"{name}: expected HTTP {expected_status}, got {status}")
    if response_body != expected_body:
        raise AssertionError(
            f"{name}: expected body {expected_body!r}, got {response_body!r}"
        )
    print(f"PASS {name}")


def wait_for_server(host, port, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with socket.create_connection((host, port), timeout=1):
                return
        except OSError:
            time.sleep(0.2)
    raise TimeoutError(f"server did not start at {host}:{port} within {timeout}s")


def expect_echo(name, args, body, content_type):
    expect_response(
        name,
        args.host,
        args.port,
        "POST",
        "/echo",
        200,
        f"bytes={len(body)}".encode(),
        body=body,
        headers={"Content-Type": content_type},
        timeout=args.timeout,
    )


def test_keep_alive(args):
    connection = http.client.HTTPConnection(args.host, args.port, timeout=args.timeout)
    try:
        for path, expected in (("/", b"hello world"), ("/hello", b"hello"), ("/", b"hello world")):
            connection.request("GET", path, headers={"Connection": "keep-alive"})
            response = connection.getresponse()
            body = response.read()
            if response.status != 200 or body != expected:
                raise AssertionError(
                    f"keep-alive {path}: got HTTP {response.status}, {body!r}"
                )
        print("PASS persistent keep-alive requests")
    finally:
        connection.close()


def test_chunked(args, chunks):
    connection = http.client.HTTPConnection(args.host, args.port, timeout=args.timeout)
    try:
        connection.putrequest("POST", "/echo")
        connection.putheader("Transfer-Encoding", "chunked")
        connection.putheader("Content-Type", "application/octet-stream")
        connection.endheaders()
        for chunk in chunks:
            connection.send(f"{len(chunk):X}\r\n".encode("ascii"))
            connection.send(chunk + b"\r\n")
        connection.send(b"0\r\n\r\n")
        response = connection.getresponse()
        body = response.read()
        expected = f"bytes={sum(map(len, chunks))}".encode()
        if response.status != 200 or body != expected:
            raise AssertionError(
                f"chunked POST: got HTTP {response.status}, {body!r}; expected {expected!r}"
            )
        print("PASS chunked POST")
    finally:
        connection.close()


def test_oversized_content_length(args):
    connection = http.client.HTTPConnection(args.host, args.port, timeout=args.timeout)
    try:
        connection.putrequest("POST", "/echo")
        connection.putheader("Content-Length", "100000001")
        connection.putheader("Connection", "close")
        connection.endheaders()
        response = connection.getresponse()
        body = response.read()
        if response.status != 413:
            raise AssertionError(f"oversized body: expected HTTP 413, got {response.status}")
        if body:
            raise AssertionError(f"oversized body: expected empty response, got {body!r}")
        print("PASS oversized Content-Length rejected before body read")
    finally:
        connection.close()


def main():
    parser = argparse.ArgumentParser(description="Exercise the water_http io_uring server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8084)
    parser.add_argument("--timeout", type=float, default=15)
    parser.add_argument("--wait-seconds", type=float, default=0)
    parser.add_argument("--heavy-bytes", type=int, default=4_000_000)
    parser.add_argument("--requests", type=int, default=16)
    parser.add_argument("--concurrency", type=int, default=4)
    args = parser.parse_args()

    if args.heavy_bytes <= 0 or args.heavy_bytes > 99_000_000:
        parser.error("--heavy-bytes must be between 1 and 99000000")
    if args.requests <= 0 or args.concurrency <= 0:
        parser.error("--requests and --concurrency must be positive")
    if args.wait_seconds > 0:
        wait_for_server(args.host, args.port, args.wait_seconds)

    expect_response(
        "GET /", args.host, args.port, "GET", "/", 200, b"hello world", timeout=args.timeout
    )
    expect_response(
        "GET /hello", args.host, args.port, "GET", "/hello", 200, b"hello", timeout=args.timeout
    )
    test_keep_alive(args)

    expect_echo("empty POST", args, b"", "text/plain")
    expect_echo("JSON POST", args, b'{"kind":"json","ok":true}', "application/json")
    expect_echo(
        "form POST",
        args,
        b"name=water_http&mode=io_uring",
        "application/x-www-form-urlencoded",
    )
    expect_echo("binary POST", args, bytes(range(256)), "application/octet-stream")

    test_chunked(args, [b"chunk-one", b"\x00binary-chunk", b"chunk-three"])

    large_body = bytes(range(256)) * (args.heavy_bytes // 256) + bytes(range(args.heavy_bytes % 256))
    expect_echo("heavy POST", args, large_body, "application/octet-stream")

    concurrent_body = large_body[: min(len(large_body), 1_000_000)]

    def send_concurrent(index):
        status, response_body = request(
            args.host,
            args.port,
            "POST",
            "/echo",
            body=concurrent_body,
            headers={"Content-Type": "application/octet-stream"},
            timeout=args.timeout,
        )
        expected = f"bytes={len(concurrent_body)}".encode()
        if status != 200 or response_body != expected:
            raise AssertionError(
                f"concurrent request {index}: got HTTP {status}, {response_body!r}"
            )

    with concurrent.futures.ThreadPoolExecutor(max_workers=args.concurrency) as pool:
        list(pool.map(send_concurrent, range(args.requests)))
    print(f"PASS {args.requests} concurrent body requests ({args.concurrency} workers)")

    test_oversized_content_length(args)
    print("All io_uring request checks passed.")


if __name__ == "__main__":
    main()