"""Real console downloads are qualified against a loopback HTTP server only."""

import json
import socket
import threading
from collections.abc import Iterator
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

from .helpers import console, release


@dataclass
class State:
    files: dict[str, bytes]
    interrupt: int = 0
    ignore_range: bool = False
    corrupt: bool = False
    ranges: list[str | None] = field(default_factory=list)
    requests: list[str] = field(default_factory=list)


@pytest.fixture
def server(tmp_path: Path) -> Iterator[tuple[str, State]]:
    directory = tmp_path / "release"
    release(directory)
    state = State({"/" + p.name: p.read_bytes() for p in directory.iterdir()})

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: object) -> None:
            pass

        def do_CONNECT(self) -> None:
            # Terminate a synthetic tunnel locally; never forward or resolve its target.
            state.requests.append("CONNECT " + self.path)
            self.send_response(200)
            self.end_headers()
            self.close_connection = False
            self.handle_one_request()

        def do_GET(self) -> None:
            state.requests.append(self.path)
            value = state.files.get(self.path)
            if value is None:
                self.send_error(404)
                return
            requested = self.headers.get("Range")
            if self.path.endswith(".tar.zst"):
                state.ranges.append(requested)
                if state.corrupt:
                    value = value[:-1] + bytes([value[-1] ^ 1])
            offset = (
                int(requested.removeprefix("bytes=").removesuffix("-"))
                if requested
                else 0
            )
            total = len(value)
            if state.ignore_range:
                offset = 0
            self.send_response(206 if offset else 200)
            self.send_header("Content-Length", str(total - offset))
            if offset:
                self.send_header("Content-Range", f"bytes {offset}-{total - 1}/{total}")
            self.end_headers()
            if state.interrupt and self.path.endswith(".tar.zst"):
                state.interrupt -= 1
                self.wfile.write(value[offset:1024])
                self.wfile.flush()
                self.connection.shutdown(socket.SHUT_RDWR)
                return
            self.wfile.write(value[offset:])

    host = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=host.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{host.server_port}", state
    finally:
        host.shutdown()
        host.server_close()
        thread.join(timeout=5)


def test_interrupted_transfer_resumes_exact_range(
    tmp_path: Path, server: tuple[str, State]
) -> None:
    url, state = server
    store = tmp_path / "store"
    # The dropped transfer resumes by itself, but only from the exact offset.
    state.interrupt, state.ignore_range = 1, True
    refused = console(store, "data", "install", "phone", "--from", url, "--yes")
    assert refused.returncode == 4 and "resume range" in refused.stderr
    assert "resuming in 1 s" in refused.stderr
    assert not (store / "active.json").exists()
    # A partial archive is never expanded.
    assert not (store / "packs").exists() and not (store / ".staging").exists()
    partial = next((store / ".downloads").glob("*.part"))
    assert partial.stat().st_size == 1024
    state.ignore_range = False
    completed = console(store, "data", "install", "phone", "--from", url)
    assert completed.returncode == 0, completed.stderr
    assert state.ranges == [None, "bytes=1024-", "bytes=1024-"]
    assert not partial.exists()
    assert console(store, "data", "verify", "--full").returncode == 0
    assert console(store, "phone", "+32", "--country", "BE").returncode == 0


def test_checksum_failure_and_atomic_activation(
    tmp_path: Path, server: tuple[str, State]
) -> None:
    url, state = server
    store = tmp_path / "store"
    state.corrupt = True
    failed = console(store, "data", "install", "phone", "--from", url)
    assert failed.returncode == 4 and "checksum" in failed.stderr
    assert not (store / "active.json").exists()
    assert not list((store / ".downloads").glob("*.part"))
    state.corrupt = False
    assert console(store, "data", "install", "phone", "--from", url).returncode == 0
    before = (store / "active.json").read_bytes()
    index = json.loads(state.files["/index.json"])
    packs = index["datasets"]["2026.10"]["packs"]
    packs["postal"] = dict(packs["phone"])
    state.files["/index.json"] = json.dumps(index).encode()
    failed = console(store, "data", "install", "phone", "postal", "--from", url)
    assert failed.returncode == 4 and "identity" in failed.stderr
    assert (store / "active.json").read_bytes() == before


def test_remote_inventory_update_and_missing_artifact(
    tmp_path: Path, server: tuple[str, State]
) -> None:
    url, state = server
    store = tmp_path / "store"
    assert console(store, "data", "install", "phone", "--from", url).returncode == 0
    listed = console(store, "data", "list", "--remote", source=url)
    assert listed.returncode == 0
    assert json.loads(listed.stdout)["format"] == 3
    checked = console(store, "data", "update", "--check", source=url)
    assert checked.returncode == 0
    assert json.loads(checked.stdout)["update_available"] is False
    index = json.loads(state.files["/index.json"])
    index["datasets"]["2027.1"] = index["datasets"]["2026.10"]
    state.files["/index.json"] = json.dumps(index).encode()
    checked = console(store, "data", "update", "--check", source=url)
    assert checked.returncode == 0
    assert json.loads(checked.stdout)["update_available"] is True
    flagged = console(store, "data", "update", "--check", "--exit-code", source=url)
    assert flagged.returncode == 10
    del state.files["/phone.tar.zst"]
    missing = console(tmp_path / "empty", "data", "install", "phone", "--from", url)
    assert missing.returncode == 4


def test_concurrent_console_install_lock(tmp_path: Path) -> None:
    import os
    import time

    source = tmp_path / "release"
    release(source)
    store = tmp_path / "store"
    store.mkdir()
    marker = store / ".lock"
    marker.write_text(
        json.dumps(
            dict(pid=os.getpid(), created_ms=int(time.time() * 1000), token="a" * 32)
        )
    )
    blocked = console(store, "data", "install", "phone", "--from", str(source))
    assert blocked.returncode == 2 and "Another install is running" in blocked.stderr
    marker.unlink()
    assert not (store / "active.json").exists()
    installed = console(store, "data", "install", "phone", "--from", str(source))
    assert installed.returncode == 0


def test_lookup_never_fetches_a_configured_release(
    tmp_path: Path, server: tuple[str, State]
) -> None:
    url, state = server
    missing = console(
        tmp_path / "empty", "reverse", "--lat", "0", "--lon", "0", source=url
    )
    assert missing.returncode == 3
    assert missing.stderr.splitlines() == [
        "core data is not installed. Install it with:",
        "thereabouts data install core",
    ]
    assert not state.requests


def test_https_proxy_environment_and_no_proxy_bypass(
    tmp_path: Path, server: tuple[str, State]
) -> None:
    url, state = server
    # The endpoint serves the tunneled request locally, without target DNS.
    proxied = console(
        tmp_path,
        "data",
        "list",
        "--remote",
        source="http://release.invalid",
        environ={"HTTPS_PROXY": url, "NO_PROXY": ""},
    )
    assert proxied.returncode == 0, proxied.stderr
    assert "CONNECT release.invalid:80" in state.requests
    direct = console(
        tmp_path,
        "data",
        "list",
        "--remote",
        source=url,
        environ={"HTTPS_PROXY": "http://127.0.0.1:1", "NO_PROXY": "127.0.0.1"},
    )
    assert direct.returncode == 0, direct.stderr
    assert state.requests[-1] == "/index.json"
