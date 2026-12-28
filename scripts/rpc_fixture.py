"""离线冒烟宿主的 RPC v9 帧和单次调用调度；帧样本由 Rust SDK 交叉校验。"""

import json
import struct

PROTOCOL_VERSION = 9


def encode_frame(message, payload=b""):
    message = dict(message)
    context = b""
    data = b""
    kind = message["type"]
    if kind == "hello":
        assert not payload, "hello frame cannot carry a binary payload"
        value = message.pop("handshake")
        data = json.dumps(value, separators=(",", ":")).encode()
        message["data_bytes"] = len(data)
    elif kind == "call":
        context = json.dumps(message.pop("context"), separators=(",", ":")).encode()
        data = json.dumps(message.pop("params"), separators=(",", ":")).encode()
        message["context_bytes"] = len(context)
        message["data_bytes"] = len(data)
    elif kind == "callback":
        data = json.dumps(message.pop("params"), separators=(",", ":")).encode()
        message["data_bytes"] = len(data)
    elif kind == "result":
        data = json.dumps(message.pop("result"), separators=(",", ":")).encode()
        message["data_bytes"] = len(data)
    elif kind == "error":
        assert not payload, "error frame cannot carry an extra payload"
        data = json.dumps(message.pop("error"), separators=(",", ":")).encode()
        message["data_bytes"] = len(data)
    elif kind == "end":
        assert not payload, "end frame cannot carry an extra payload"
        error = message.pop("error", None)
        if error is not None:
            data = json.dumps(error, separators=(",", ":")).encode()
        message["data_bytes"] = len(data)
    meta = json.dumps(message, separators=(",", ":")).encode()
    return struct.pack(">IQ", len(meta), len(context) + len(data) + len(payload)) + meta + context + data + payload


def decode_frame(meta, payload):
    message = json.loads(meta)
    kind = message["type"]
    if kind == "call":
        ctx_len = message.pop("context_bytes")
        data_len = message.pop("data_bytes")
        assert 0 < ctx_len <= len(payload) and 0 < data_len <= len(payload) - ctx_len
        ctx_bytes, rest = payload[:ctx_len], payload[ctx_len:]
        data_bytes, payload = rest[:data_len], rest[data_len:]
        message["context"] = json.loads(ctx_bytes)
        message["params"] = json.loads(data_bytes)
        return message, payload
    if kind in ("hello", "callback", "result", "error", "end"):
        data_len = message.pop("data_bytes")
        assert 0 <= data_len <= len(payload)
        data_bytes, payload = payload[:data_len], payload[data_len:]
        if kind == "hello":
            assert data_len > 0 and not payload
            message["handshake"] = json.loads(data_bytes)
        elif kind == "callback":
            assert data_len > 0
            message["params"] = json.loads(data_bytes)
        elif kind == "result":
            assert data_len > 0
            message["result"] = json.loads(data_bytes)
        elif kind == "error":
            assert data_len > 0
            message["error"] = json.loads(data_bytes)
        elif kind == "end":
            message["error"] = json.loads(data_bytes) if data_len else None
        return message, payload
    assert kind == "stream" or not payload, message
    return message, payload


class CallSchedule:
    """即使回调已返回，也要等 Resume 后授权；消费通知才释放驻留结果。"""

    def __init__(self, parent_id):
        self.parent_id = parent_id
        self.epoch = 0
        self.suspended = False
        self.resident = set()

    def observe(self, message, payload=b""):
        kind = message["type"]
        if kind == "callback":
            assert not self.suspended and message["parent_id"] == self.parent_id
            assert message["id"] not in self.resident
            self.resident.add(message["id"])
        elif kind == "suspend":
            assert not payload and not self.suspended
            assert message["id"] == self.parent_id and message["epoch"] == self.epoch + 1
            self.epoch = message["epoch"]
            self.suspended = True
        elif kind == "resume":
            assert not payload and self.suspended
            assert (message["id"], message["epoch"]) == (self.parent_id, self.epoch)
            self.suspended = False
            return {"type": "resumed", "id": self.parent_id, "epoch": self.epoch}
        elif kind == "callback_consumed":
            assert not payload and not self.suspended
            assert message["parent_id"] == self.parent_id
            self.resident.remove(message["id"])
        elif kind == "result":
            assert message["id"] == self.parent_id and not self.suspended and not self.resident
        else:
            raise AssertionError(f"unexpected RPC v9 message: {message}")
