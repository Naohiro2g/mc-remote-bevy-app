#!/usr/bin/env python3
"""End-to-end verifier against a running .NET sandbox server (v2400.0.0 / v2321.2.0 LTS)."""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import socket
import struct
import sys
import time
import urllib.request

WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


class SimpleWsClient:
    """Minimal RFC 6455 WebSocket text client using Python stdlib sockets."""

    def __init__(self, host: str, port: int, path_with_query: str, timeout: float = 10.0) -> None:
        self.sock = socket.create_connection((host, port), timeout=timeout)
        self.sock.settimeout(timeout)
        self._buf = bytearray()

        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {path_with_query} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n"
            "\r\n"
        )
        self.sock.sendall(req.encode("ascii"))

        while b"\r\n\r\n" not in self._buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("WebSocket handshake closed unexpectedly")
            self._buf.extend(chunk)

        sep = self._buf.index(b"\r\n\r\n")
        header_raw = bytes(self._buf[:sep]).decode("latin1")
        del self._buf[: sep + 4]
        status_line = header_raw.split("\r\n", 1)[0]
        if "101" not in status_line:
            raise RuntimeError(f"WebSocket upgrade failed: {status_line}")

        expected_accept = base64.b64encode(
            hashlib.sha1((key + WS_GUID).encode("ascii")).digest()
        ).decode("ascii")
        if expected_accept not in header_raw:
            raise RuntimeError("WebSocket Sec-WebSocket-Accept mismatch")

    def _read_exact(self, n: int) -> bytes:
        while len(self._buf) < n:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("WebSocket connection closed while reading frame")
            self._buf.extend(chunk)
        out = bytes(self._buf[:n])
        del self._buf[:n]
        return out

    def send_text(self, text: str) -> None:
        self._send_frame(0x1, text.encode("utf-8"))

    def _send_frame(self, opcode: int, payload: bytes) -> None:
        mask = os.urandom(4)
        header = bytearray([0x80 | opcode])
        length = len(payload)
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        header.extend(mask)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
        self.sock.sendall(bytes(header) + masked)

    def recv_json(self, timeout: float = 10.0) -> dict:
        deadline = time.monotonic() + timeout
        fragments = bytearray()
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("Timed out waiting for WebSocket JSON message")
            self.sock.settimeout(remaining)
            b1, b2 = self._read_exact(2)
            fin = (b1 & 0x80) != 0
            opcode = b1 & 0x0F
            masked = (b2 & 0x80) != 0
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._read_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._read_exact(8))[0]
            mask_key = self._read_exact(4) if masked else b""
            payload = self._read_exact(length)
            if masked:
                payload = bytes(b ^ mask_key[i % 4] for i, b in enumerate(payload))

            if opcode == 0x8:
                raise RuntimeError("WebSocket closed by server")
            if opcode == 0x9:
                self._send_frame(0xA, payload)
                continue
            if opcode in (0x1, 0x0):
                fragments.extend(payload)
                if fin:
                    return json.loads(bytes(fragments).decode("utf-8"))

    def close(self) -> None:
        try:
            self._send_frame(0x8, b"")
        except OSError:
            pass
        self.sock.close()


class TcpJsonRpcClient:
    """Line-delimited JSON-RPC 2.0 client for .NET sandbox TCP port."""

    def __init__(self, host: str, port: int, timeout: float = 10.0) -> None:
        self.sock = socket.create_connection((host, port), timeout=timeout)
        self.sock.settimeout(timeout)
        self._file = self.sock.makefile("r", encoding="utf-8")
        self._next_id = 1

    def call(self, method: str, params: dict | list | None = None) -> object:
        req = {
            "jsonrpc": "2.0",
            "id": self._next_id,
            "method": method,
            "params": {} if params is None else params,
        }
        self._next_id += 1
        line = json.dumps(req, separators=(",", ":")) + "\n"
        self.sock.sendall(line.encode("utf-8"))
        resp_line = self._file.readline()
        if not resp_line:
            raise RuntimeError(f"TCP closed while waiting for {method}")
        resp = json.loads(resp_line)
        if "error" in resp and resp["error"] is not None:
            raise RuntimeError(f"RPC {method} error: {resp['error']}")
        return resp["result"]

    def close(self) -> None:
        self._file.close()
        self.sock.close()


def recv_until(ws: SimpleWsClient, predicate, timeout: float = 10.0) -> dict:
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError("Did not observe expected WebSocket event in time")
        msg = ws.recv_json(timeout=remaining)
        if predicate(msg):
            return msg


def format_pair_code(raw: str) -> str:
    digits = "".join(ch for ch in raw if ch.isdigit())
    if len(digits) == 6:
        return f"{digits[:3]}-{digits[3:]}"
    return raw


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--http-port", type=int, default=5080)
    parser.add_argument("--tcp-port", type=int, default=25585)
    parser.add_argument(
        "--protocol",
        default=None,
        help="override protocol version for hello (defaults to /healthz protocol)",
    )
    args = parser.parse_args()

    with urllib.request.urlopen(f"http://{args.host}:{args.http_port}/healthz", timeout=5) as resp:
        healthz = json.loads(resp.read().decode("utf-8"))

    protocol = args.protocol or healthz.get("protocol") or "24.0.0"
    viewer_id = "v_" + os.urandom(16).hex()
    ws = SimpleWsClient(args.host, args.http_port, f"/ws/sync?viewerId={viewer_id}")
    rpc = TcpJsonRpcClient(args.host, args.tcp_port)

    try:
        snapshot = recv_until(ws, lambda m: m.get("type") == "snapshot")

        pair_begin = rpc.call(
            "auth.pairBegin",
            {
                "token_type": "session",
                "client": {"name": "verify-sandbox-ws", "version": "2400.4.0", "locale": "ja"},
            },
        )
        assert isinstance(pair_begin, dict)
        pair_code = format_pair_code(str(pair_begin["pair_code"]))
        pairing_id = str(pair_begin["pairing_id"])

        ws.send_text(
            json.dumps(
                {
                    "type": "chat",
                    "viewerId": viewer_id,
                    "message": f"/mcremote pair {pair_code}",
                }
            )
        )
        pair_res = recv_until(ws, lambda m: m.get("type") == "pairResult")
        if not pair_res.get("approved"):
            raise RuntimeError(f"Pairing was not approved: {pair_res}")

        poll = rpc.call("auth.pairPoll", {"pairing_id": pairing_id})
        assert isinstance(poll, dict)
        if poll.get("status") != "ok":
            raise RuntimeError(f"Unexpected pairPoll status: {poll}")
        token = str(poll["token"])

        hello_res = rpc.call(
            "hello",
            {
                "protocol": protocol,
                "client": {"name": "verify-sandbox-ws", "version": "2400.4.0", "locale": "ja"},
                "auth": {"token": token},
            },
        )
        assert isinstance(hello_res, dict)

        marker = f"bevy-verify-{os.urandom(3).hex()}"
        ws.send_text(json.dumps({"type": "chat", "viewerId": viewer_id, "message": marker}))
        recv_until(ws, lambda m: m.get("type") == "chat" and marker in m.get("message", ""))

        ws.send_text(
            json.dumps(
                {
                    "type": "playerPose",
                    "viewerId": viewer_id,
                    "poseSeq": 0,
                    "pos": [100.5, 63.0, 114.5],
                    "yaw": -180.0,
                    "pitch": 0.0,
                }
            )
        )

        rpc.call(
            "world.setBlock",
            [0, 64, 0, {"block_id": "minecraft:gold_block", "state": {}}],
        )
        delta_place = recv_until(
            ws,
            lambda m: m.get("type") == "blockDelta"
            and m.get("block", {}).get("block_id") == "minecraft:gold_block",
        )

        rpc.call(
            "world.setBlock",
            [0, 64, 0, {"block_id": "minecraft:air", "state": {}}],
        )
        recv_until(
            ws,
            lambda m: m.get("type") == "blockDelta"
            and m.get("block", {}).get("block_id") == "minecraft:air",
        )

        summary = {
            "status": "OK",
            "healthz_version": healthz.get("version"),
            "healthz_protocol": healthz.get("protocol"),
            "hello_server_version": hello_res.get("server", {}).get("version"),
            "snapshot_regions": len(snapshot.get("regions", [])),
            "paired_stream": pair_res.get("activeStream", {}).get("streamId"),
            "placed_delta_seq": delta_place.get("seq"),
        }
        print(json.dumps(summary, ensure_ascii=False))
    finally:
        ws.close()
        rpc.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
