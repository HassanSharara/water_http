#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DOCKER_IMAGE="${IO_URING_DOCKER_IMAGE:-rust:latest}"

docker run --rm --privileged \
    -v "$ROOT_DIR:/work" \
    -w /work \
    "$DOCKER_IMAGE" \
    sh -eu -c '
        export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/water-http-io-uring-target}"
        cargo build --bin io_uring --features use_io_uring,thread_shared_struct,accept_transfer_chunked

        "$CARGO_TARGET_DIR/debug/io_uring" &
        server_pid=$!

        cleanup() {
            kill "$server_pid" 2>/dev/null || true
            wait "$server_pid" 2>/dev/null || true
        }
        trap cleanup EXIT INT TERM

        python3 script_tests/io_uring/run.py --wait-seconds 30
    '