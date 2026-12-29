#!/usr/bin/env python3
"""Non-Rust smoke test: load the built cdylib with ctypes and use the C ABI.

Usage (after `cargo build -p agfm-core-ffi --locked`):
    python protocol/ffi/tests/c_abi_smoke.py [path/to/library]

The script creates a temporary workspace, checks the protocol version, the JSON
response/out_len/NUL contract, a busy-workspace open error, NULL-handle misuse and
scoped-open rejection with a bad token. It is intentionally dependency-free.
"""

import ctypes
import json
import os
from pathlib import Path
import sys
import tempfile


def library_candidates() -> list[Path]:
    root = Path(__file__).resolve().parents[3]
    names = [
        "agfm_core_ffi.dll",
        "libagfm_core_ffi.so",
        "libagfm_core_ffi.dylib",
    ]
    return [root / "target" / profile / name for profile in ("debug", "release") for name in names]


def load_library() -> ctypes.CDLL:
    if len(sys.argv) > 2:
        raise SystemExit("usage: c_abi_smoke.py [path/to/library]")
    candidates = [Path(sys.argv[1])] if len(sys.argv) == 2 else library_candidates()
    path = next((p for p in candidates if p.is_file()), None)
    if path is None:
        raise SystemExit(
            "agfm_core_ffi library not found; run `cargo build -p agfm-core-ffi --locked` first"
        )
    if hasattr(os, "add_dll_directory"):
        os.add_dll_directory(str(path.parent))
    return ctypes.CDLL(str(path))


def take_string(lib: ctypes.CDLL, pointer: int, length: int) -> bytes:
    assert pointer, "expected an allocated JSON string"
    data = ctypes.string_at(pointer, length)
    assert ctypes.string_at(pointer, length + 1)[-1] == 0, "response is not NUL-terminated"
    lib.agfm_string_free(ctypes.c_void_p(pointer))
    return data


def take_error(lib: ctypes.CDLL, pointer: int) -> str:
    assert pointer, "expected an allocated error string"
    text = ctypes.string_at(pointer).decode("utf-8")
    lib.agfm_string_free(ctypes.c_void_p(pointer))
    return text


def main() -> None:
    lib = load_library()
    lib.agfm_protocol_version.argtypes = []
    lib.agfm_protocol_version.restype = ctypes.c_uint32
    lib.agfm_engine_open.argtypes = [ctypes.c_char_p, ctypes.POINTER(ctypes.c_void_p)]
    lib.agfm_engine_open.restype = ctypes.c_void_p
    lib.agfm_scoped_engine_open.argtypes = [
        ctypes.c_char_p,
        ctypes.c_char_p,
        ctypes.POINTER(ctypes.c_void_p),
    ]
    lib.agfm_scoped_engine_open.restype = ctypes.c_void_p
    lib.agfm_engine_execute_json.argtypes = [
        ctypes.c_void_p,
        ctypes.c_char_p,
        ctypes.POINTER(ctypes.c_size_t),
    ]
    lib.agfm_engine_execute_json.restype = ctypes.c_void_p
    lib.agfm_engine_free.argtypes = [ctypes.c_void_p]
    lib.agfm_engine_free.restype = None
    lib.agfm_string_free.argtypes = [ctypes.c_void_p]
    lib.agfm_string_free.restype = None

    assert lib.agfm_protocol_version() == 10
    with tempfile.TemporaryDirectory(prefix="agfm-ctypes-") as workspace:
        path = workspace.encode("utf-8")
        error = ctypes.c_void_p()
        engine = lib.agfm_engine_open(path, ctypes.byref(error))
        assert engine and not error.value, take_error(lib, error.value) if error.value else None
        try:
            length = ctypes.c_size_t(0)
            request = json.dumps({"protocol_version": 10, "op": "status"}).encode("utf-8")
            reply = lib.agfm_engine_execute_json(engine, request, ctypes.byref(length))
            data = take_string(lib, reply, length.value)
            envelope = json.loads(data)
            assert envelope["ok"] is True and length.value == len(data), envelope
            remember = json.dumps({
                "protocol_version": 10,
                "op": "remember",
                "params": {
                    "text": "alpha 默认端口是 7000",
                    "category": "project_facts",
                    "doc_id": "ffi_passage",
                    "tags": ["network"],
                },
            }).encode("utf-8")
            reply = lib.agfm_engine_execute_json(engine, remember, ctypes.byref(length))
            remembered = json.loads(take_string(lib, reply, length.value))
            assert remembered["ok"] is True, remembered
            passage_request = json.dumps({
                "protocol_version": 10,
                "op": "recall",
                "params": {
                    "query": "默认端口",
                    "mode": "bm25",
                    "passages": True,
                    "passage_chars": 6,
                    "passage_overlap": 1,
                    "required_tags": ["network"],
                },
            }).encode("utf-8")
            reply = lib.agfm_engine_execute_json(engine, passage_request, ctypes.byref(length))
            passage_reply = json.loads(take_string(lib, reply, length.value))
            assert passage_reply["ok"] is True, passage_reply
            assert passage_reply["result"]["hits"] == []
            assert passage_reply["result"]["passages"][0]["doc_id"] == "ffi_passage"
            assert "默认端口" in passage_reply["result"]["passages"][0]["passage"]

            misuse_len = ctypes.c_size_t(0)
            misuse = lib.agfm_engine_execute_json(
                None, b"{}", ctypes.byref(misuse_len)
            )
            misuse_json = json.loads(take_string(lib, misuse, misuse_len.value))
            assert misuse_json["ok"] is False and "error" in misuse_json

            busy_error = ctypes.c_void_p()
            busy = lib.agfm_engine_open(path, ctypes.byref(busy_error))
            assert not busy and busy_error.value
            busy_text = take_error(lib, busy_error.value)
            assert busy_text
        finally:
            lib.agfm_engine_free(engine)

        bad_token_error = ctypes.c_void_p()
        scoped = lib.agfm_scoped_engine_open(
            path, b"not-a-real-token", ctypes.byref(bad_token_error)
        )
        assert not scoped and bad_token_error.value
        bad_token_text = take_error(lib, bad_token_error.value)
        assert bad_token_text

        print(
            "ctypes smoke OK: protocol_version=10, status_bytes="
            f"{length.value}, busy_error_bytes={len(busy_text.encode('utf-8'))}, "
            f"bad_token_error_bytes={len(bad_token_text.encode('utf-8'))}"
        )


if __name__ == "__main__":
    main()
