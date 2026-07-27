# ADH DoctorReport API Reference

状态：随 ADH release 整体发布的设计规范

日期：2026-07-13

本文档定义 `adh doctor --json`、平台 status capability 和安装/发布 gate 共用的诊断 DTO。Windows、macOS、CLI、npm launcher 和测试不得维护各自的顶层 schema。

## 1. Canonical DTO

```python
@dataclass(frozen=True)
class DoctorIssue:
    code: str
    severity: Literal["info", "warning", "error"]
    message: str
    recovery: str | None

@dataclass(frozen=True)
class InstallIdentity:
    install_channel: Literal["windows_zip", "windows_npm", "windows_installer", "macos_app", "homebrew_cask", "macos_npm", "dev"]
    install_root: str
    runtime_id: str

@dataclass(frozen=True)
class DoctorReport:
    adh_version: str
    platform: Literal["windows", "macos"]
    mode: Literal["dev", "release"]
    ready: bool
    issues: tuple[DoctorIssue, ...]
    next_action: str | None
    install: InstallIdentity
    platform_details: dict[str, JSONValue]
```

## 2. 顶层规则

- `ready=true` 时 `issues` 可以包含 `info`/`warning`，但不得包含 `error`。
- `ready=false` 时至少有一个 `error` issue，并由 `next_action` 给出最高优先级的可执行恢复动作。
- 没有恢复动作时 `next_action=null`；禁止使用字符串 `"none"`、空字符串或缺失字段表达同一状态。
- `issues[].code` 是稳定机器接口；`message` 供人阅读，调用方不得解析 message。
- `issues[].recovery` 可以比顶层 `next_action` 更具体；没有恢复建议时为 `null`。
- OS 权限、签名、IPC、capture、input、integrity、TCC 等字段全部进入 `platform_details`。
- DoctorReport 不维护独立 schema version。读取方必须先验证 `adh_version` 与 `install.runtime_id` 同本地组件完全一致；任一不一致都拒绝继续执行或诊断修复以外的操作。

## 3. 安装身份

`install_root` 是当前正在运行的 `adh` launcher 最终解析到的 product root，不假设固定为 Program Files：

```text
Windows ZIP   → extracted portable root
Windows npm   → npm package platform runtime root
Windows installer → %LOCALAPPDATA%\Programs\ADH（per-user）
macOS         → ADH.app bundle root
dev           → staged dev runtime root
```

所有 sibling binaries、Python runtime、manifest 和 package lock 都从 launcher/executable 的真实位置 self-relative 解析。`runtime_id` 只由 `adh_version`、platform、architecture、pinned Python provider artifact SHA-256 和 base package lock SHA-256 这五个锁定输入的 canonical JSON SHA-256 派生；canonical JSON 使用 UTF-8、字段名升序、无空白。`runtime_id` 不得依赖 `runtime-manifest.json` 本身或 payload/channel archive checksum；manifest 只记录已派生的结果。CLI、daemon、worker、driver、MCP launcher 和 Robot runner 必须报告同一个值。

## 4. 最小示例

```json
{
  "adh_version": "0.1.0",
  "platform": "windows",
  "mode": "release",
  "ready": false,
  "issues": [
    {
      "code": "daemon_unavailable",
      "severity": "error",
      "message": "ADH daemon is not reachable.",
      "recovery": "start_daemon"
    }
  ],
  "next_action": "start_daemon",
  "install": {
    "install_channel": "windows_npm",
    "install_root": "C:\\Users\\user\\AppData\\Roaming\\npm\\node_modules\\@adhq\\adh\\dist\\windows\\x64",
    "runtime_id": "adh-python-cp312-win-x64-0.1.0"
  },
  "platform_details": {
    "ipc": {"reachable": false},
    "security": {"process_integrity": "medium"},
    "python_runtime": {
      "mode": "embedded",
      "abi": "cp312",
      "manifest_valid": true
    },
    "python_execution": {
      "worker_ready": false,
      "environment_switching": false
    }
  }
}
```

### 4.1 Restricted-host named-pipe denial

Windows CLI clients must distinguish a missing/unreachable daemon from a host
token that is denied access to the current user/session named pipe:

- missing pipe or connection timeout: issue code `daemon_unavailable`, recovery
  and `next_action` are `start_daemon`;
- Win32 `ERROR_ACCESS_DENIED` / Rust `PermissionDenied`: issue code
  `sandbox_ipc_denied`, recovery and `next_action` are
  `use_registered_mcp_or_run_cli_outside_sandbox`.

For `sandbox_ipc_denied`, `platform_details.ipc` reports the pipe name,
transport, access-denied flag, and original OS error. `client_identity` reports
the current SID, Terminal Session, desktop, and integrity when available. The
recovery must not start another daemon or weaken the named-pipe DACL. A Codex
host with registered ADH MCP tools uses that host-managed MCP connection;
CLI-only diagnostics run outside the host shell sandbox.

## 5. Windows first-usable readiness

Windows `platform_details` 必须包含由 canonical capability registry 生成的 public API readiness，不维护手写方法数量：

```json
{
  "public_api": {
    "ready_methods": [
      "connect",
      "list_apps",
      "list_windows",
      "get_window",
      "launch_app",
      "focus_window",
      "observe",
      "click",
      "double_click",
      "perform_secondary",
      "type_text",
      "set_value",
      "press_key",
      "scroll",
      "drag",
      "verify"
    ],
    "unavailable_methods": {},
    "unavailable_options": {
      "action.delivery.background": "not_in_windows_first_usable",
      "action.verify.tree": "not_in_windows_first_usable",
      "action.verify.screenshot": "not_in_windows_first_usable"
    },
    "ready_options": {
      "action.delivery": ["auto", "foreground"],
      "action.verify": ["auto", "none"],
      "observe.include_actions": ["false", "true"],
      "click.target": ["element", "point"],
      "double_click.target": ["element", "point"],
      "perform_secondary.target": ["element_action"],
      "type_text.target": ["element", "window"],
      "set_value.target": ["element"],
      "press_key.input": ["key", "keys"],
      "scroll.target": ["element", "point", "window_center"],
      "drag.target": ["point_pair"],
      "verify.condition": ["text_visible", "tree_contains", "window_title_contains", "element_exists", "element_enabled", "element_focused"]
    }
  }
}
```

这些字段是当前 `adh_version` 的能力 metadata，不是独立 profile/contract version。registry、daemon router、SDK readiness、DoctorReport 和生成文档任一 drift 都必须使 CI 失败。

implementation plan Stage 2 的 native-only dev install 必须返回 `ready=false`，包含 `embedded_runtime_not_staged` error issue，`next_action="repair_python_runtime"`，并报告 `python_execution.worker_ready=false`；不得广告 `adh python` 或 MCP ready。Stage 5 完整 runtime/worker dev payload 可以报告 worker probe ready，但在 Execution Service/adapter 尚未完成时产品整体仍为 `ready=false`，包含 `python_execution_service_not_staged` issue，`next_action=null`，并明确标记 `development_intermediate=true`。Stage 6/M2 gate 必须返回 `ready=true`、不存在 error issue，并证明 CLI、daemon、driver、worker 和 runtime manifest 分别报告完全相同的 `adh_version + runtime_id`。

## 6. Conformance

实现必须提供：

1. Windows/macOS/dev/release fixtures 的 JSON Schema validation；
2. `next_action=null` 与 error recovery 的 invariant tests；
3. ZIP/npm/MSI/app/dev install identity fixtures；
4. CLI status、platform status、release verifier 对同一 DTO 的 round-trip tests；
5. `adh_version` 或 `runtime_id` 不一致时，在执行任何桌面动作前拒绝的 conformance test。
6. Windows public method+option readiness 与 capability registry 的 generated inventory diff；
7. Stage 2 native-only `ready=false`、Stage 5 development intermediate `ready=false` 与 Stage 6 full-runtime `ready=true` fixtures；
8. CLI、daemon、driver、worker 和 runtime manifest 独立 provenance 的 exact identity test。
