from __future__ import annotations

import ctypes
import json
import os
from ctypes import wintypes
from dataclasses import dataclass
from pathlib import Path

from adh.sdk.protocol import VersionIdentity


@dataclass(frozen=True)
class WindowsEndpoint:
    pipe_name: str
    install_root: Path
    identity: VersionIdentity
    user_sid: str
    terminal_session_id: int


def dev_pipe_name(user_sid: str, terminal_session_id: int) -> str:
    if not user_sid.startswith("S-1-"):
        raise ValueError("user_sid must be a Windows SID")
    if terminal_session_id < 0:
        raise ValueError("terminal_session_id cannot be negative")
    return rf"\\.\pipe\adh-dev-session-{user_sid}-{terminal_session_id}"


def resolve_dev_endpoint() -> WindowsEndpoint:
    if os.name != "nt":
        raise OSError("Windows endpoint discovery is only available on Windows")
    local_app_data = os.environ.get("LOCALAPPDATA")
    if not local_app_data:
        raise OSError("LOCALAPPDATA is not set")
    install_root = Path(local_app_data) / "ADH Dev"
    manifest_path = install_root / "runtime-manifest.dev.json"
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise OSError(f"cannot read Windows runtime manifest at {manifest_path}") from exc
    user_sid = _current_user_sid()
    terminal_session_id = _current_terminal_session_id()
    return WindowsEndpoint(
        pipe_name=dev_pipe_name(user_sid, terminal_session_id),
        install_root=install_root,
        identity=VersionIdentity(str(manifest["adh_version"]), str(manifest["runtime_id"])),
        user_sid=user_sid,
        terminal_session_id=terminal_session_id,
    )


def _current_terminal_session_id() -> int:
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.GetCurrentProcessId.restype = wintypes.DWORD
    process_id_to_session_id = kernel32.ProcessIdToSessionId
    process_id_to_session_id.argtypes = [wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
    process_id_to_session_id.restype = wintypes.BOOL
    session_id = wintypes.DWORD()
    if not process_id_to_session_id(kernel32.GetCurrentProcessId(), ctypes.byref(session_id)):
        raise ctypes.WinError(ctypes.get_last_error())
    return int(session_id.value)


def _current_user_sid() -> str:
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    advapi32 = ctypes.WinDLL("advapi32", use_last_error=True)
    kernel32.GetCurrentProcess.restype = wintypes.HANDLE
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CloseHandle.restype = wintypes.BOOL
    kernel32.LocalFree.argtypes = [ctypes.c_void_p]
    kernel32.LocalFree.restype = ctypes.c_void_p
    advapi32.OpenProcessToken.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.HANDLE),
    ]
    advapi32.OpenProcessToken.restype = wintypes.BOOL
    advapi32.GetTokenInformation.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        ctypes.c_void_p,
        wintypes.DWORD,
        ctypes.POINTER(wintypes.DWORD),
    ]
    advapi32.GetTokenInformation.restype = wintypes.BOOL
    advapi32.ConvertSidToStringSidW.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(wintypes.LPWSTR),
    ]
    advapi32.ConvertSidToStringSidW.restype = wintypes.BOOL
    token = wintypes.HANDLE()
    TOKEN_QUERY = 0x0008
    if not advapi32.OpenProcessToken(kernel32.GetCurrentProcess(), TOKEN_QUERY, ctypes.byref(token)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        required = wintypes.DWORD()
        TokenUser = 1
        advapi32.GetTokenInformation(token, TokenUser, None, 0, ctypes.byref(required))
        buffer = ctypes.create_string_buffer(required.value)
        if not advapi32.GetTokenInformation(
            token, TokenUser, buffer, required, ctypes.byref(required)
        ):
            raise ctypes.WinError(ctypes.get_last_error())
        sid_pointer = ctypes.cast(buffer, ctypes.POINTER(ctypes.c_void_p)).contents.value
        string_sid = wintypes.LPWSTR()
        if not advapi32.ConvertSidToStringSidW(sid_pointer, ctypes.byref(string_sid)):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            return str(string_sid.value)
        finally:
            kernel32.LocalFree(string_sid)
    finally:
        kernel32.CloseHandle(token)


__all__ = ["WindowsEndpoint", "dev_pipe_name", "resolve_dev_endpoint"]
