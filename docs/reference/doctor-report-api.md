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
    install_channel: Literal["windows_zip", "windows_npm", "windows_msi", "macos_app", "homebrew_cask", "macos_npm", "dev"]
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
Windows MSI   → C:\Program Files\ADH（默认，可由安装器变更）
macOS         → ADH.app bundle root
dev           → staged dev runtime root
```

所有 sibling binaries、Python runtime、manifest 和 package lock 都从 launcher/executable 的真实位置 self-relative 解析。`runtime_id` 由 product version、platform、architecture、runtime manifest checksum 和 base package lock identity 派生；CLI、daemon、worker、driver、MCP launcher 和 Robot runner 必须报告同一个值。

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

## 5. Conformance

实现必须提供：

1. Windows/macOS/dev/release fixtures 的 JSON Schema validation；
2. `next_action=null` 与 error recovery 的 invariant tests；
3. ZIP/npm/MSI/app/dev install identity fixtures；
4. CLI status、platform status、release verifier 对同一 DTO 的 round-trip tests；
5. `adh_version` 或 `runtime_id` 不一致时，在执行任何桌面动作前拒绝的 conformance test。
