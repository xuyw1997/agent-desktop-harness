# ADH Windows Runtime 与源码分层设计

日期：2026-07-09

本文补齐 Windows 端从平台能力设计到工程落地之间的层次。它不重复工具表、action path、权限字段；这些仍由 `agent-computer-use-windows-platform-design.md` 负责。本文只定义：

- Windows 进程边界
- `native/windows` 目标目录
- daemon / driver / protocol / session 的职责
- Python CLI 与 Windows native runtime 的连接方式
- 当前 MVP 到 Windows first usable 的迁移顺序

## 1. Runtime 边界

Windows 端固定为三层 runtime：

```text
adh.exe / adh Python CLI / MCP / Robot library
        ↓ named pipe client
adhd.exe
        ├─ owns session lifecycle
        ├─ owns policy + event log + artifact paths
        ├─ owns named pipe ACL
        └─ supervises
             ↓
        adh-windows-driver.exe
             ├─ UIA / MSAA
             ├─ HWND / Win32 windowing
             ├─ WGC / PrintWindow / DXGI capture
             ├─ SendInput / PostMessage / synthetic input
             └─ Windows diagnostics probes
```

设计原则：

- CLI、MCP、Robot library 不直接调用 UIA、Win32、WGC、SendInput。
- `adhd.exe` 是当前用户 session 的可信调度者，不做跨用户、跨 desktop、LocalSystem 服务。
- `adh-windows-driver.exe` 执行所有平台敏感 API，但不拥有长期产品状态。
- `snapshot_id + element_index` 的完整记录由 session 层保存；native UIA handle 只留在 driver 进程或 driver-owned cache 中。
- event log 与 artifact path 由 daemon 统一分配，避免 driver 直接决定用户可见目录结构。

## 2. `native/windows` 目标目录

目标目录：

```text
native/windows/
  ADH.Windows.sln
  Directory.Build.props
  src/
    AdhDaemon/
      Program.cs
      DaemonHost.cs
      DriverSupervisor.cs
      PipeServer.cs
      PipeSecurity.cs
      SessionLocator.cs
      EventLogWriter.cs
      ArtifactStore.cs
      PolicyGate.cs
      DoctorCommand.cs
    AdhWindowsDriver/
      Program.cs
      DriverHost.cs
      CommandRouter.cs
      UIA/
        UIAClient.cs
        UIATreeWalker.cs
        UIANormalizer.cs
        UIAActionDispatcher.cs
        UIAElementResolver.cs
        UIAPatternReader.cs
      MSAA/
        MSAAFallback.cs
      Windowing/
        WindowEnumerator.cs
        ForegroundGuard.cs
        HwndInspector.cs
        DwmBounds.cs
        AumidResolver.cs
      Capture/
        WgcCapture.cs
        PrintWindowCapture.cs
        DxgiDisplayCapture.cs
        CoordinateMapper.cs
        ScreenshotWriter.cs
      Input/
        DispatchPlanner.cs
        PostMessageInput.cs
        SendInputInput.cs
        KeySequenceMapper.cs
        ClipboardTextInput.cs
        SilentDropMatrix.cs
      Diagnostics/
        TokenDiagnostics.cs
        UipiDiagnostics.cs
        PipeDiagnostics.cs
        CaptureProbe.cs
        InputProbe.cs
        UiaProbe.cs
      Policy/
        SensitiveWindowPolicy.cs
        RiskPolicy.cs
      OCR/
        WindowsOcr.cs
    AdhProtocol/
      Command.cs
      Response.cs
      Observation.cs
      ElementRecord.cs
      ActionResult.cs
      Diagnostics.cs
      JsonCodec.cs
      ProtocolVersion.cs
  tests/
    AdhProtocolTests/
    AdhDaemonTests/
    AdhWindowsDriverTests/
    ContractFixtures/
```

第一版可以用 C# / .NET NativeAOT，也可以改为 Rust 或 C++。目录职责不绑定语言；只要求二进制边界、协议 DTO、日志语义稳定。

## 3. 模块职责

| 模块 | 职责 | 不允许做的事 |
|---|---|---|
| `AdhDaemon` | 当前用户 session daemon、named pipe server、driver supervision、policy gate、event/artifact 写入 | 不直接调用 UIA / WGC / SendInput |
| `AdhProtocol` | pipe DTO、错误类型、JSON codec、协议版本、contract fixtures | 不引用 Win32/UIA native handle |
| `AdhWindowsDriver` | Windows 平台 API 聚合与 command routing | 不决定持久 session 目录 |
| `UIA` | UIA tree walk、normalize、pattern/action、element resolve/relocate | 不把 UIA raw tree 直接暴露给 MCP |
| `MSAA` | UIA 不足时的 legacy fallback | 不作为第一选择覆盖 UIA selector |
| `Windowing` | HWND 枚举、DWM bounds、foreground guard、AUMID/AppX 识别 | 不静默抢前台 |
| `Capture` | WGC、PrintWindow、DXGI、截图 artifact、坐标映射 | 不吞掉黑屏/空图原因 |
| `Input` | action rung 选择、PostMessage、SendInput、键盘映射、剪贴板 fallback、silent-drop 判断 | 不在 background 模式里偷偷 foreground |
| `Diagnostics` | integrity、UIPI、UIAccess、pipe ACL、WGC、UIA、input probes | 不修改系统状态，repair 命令另行处理 |
| `Policy` | sensitive app/window deny、foreground/global input risk、agent host 防误点 | 不吞掉 deny reason |
| `OCR` | Windows OCR worker 调度 | 不作为 UIA tree 缺失的第一 fallback |

## 4. Python 侧边界

目标 Python 目录：

```text
adh/
  ipc/
    windows_client.py
  platforms/
    windows.py
```

`adh/platforms/windows.py` 只做：

- 启动或发现 `adhd.exe`。
- 连接当前 user SID 对应 named pipe。
- 发送稳定 protocol command。
- 把 daemon 返回转成共享 `Observation` / `ActionResult` 模型。
- 将 `adh dev smoke` 与 Windows real app case 串起来。

它不做：

- 直接加载 `UIAutomationClient`。
- 直接调用 `user32.dll`。
- 直接截图。
- 直接写 UIA element cache。

## 5. Session 与 native handle

Windows 必须和共享 element index 设计对齐：

```text
observe
  → daemon allocates snapshot_id
  → driver walks UIA/MSAA/HWND
  → driver returns normalized element records + native cache ids
  → daemon writes tree.txt / elements.jsonl / snapshot.meta.json / screenshot.png
  → agent sees compact tree lines + screenshot
```

动作解析：

```text
click / type_text / set_value
  → CLI sends snapshot_id + element_index
  → daemon loads snapshot metadata
  → driver validates native cache id / selector
  → driver relocates if safe
  → driver selects action rung
  → daemon writes event log
```

`element_token` 可作为 opaque convenience handle，但不能替代 `snapshot_id + element_index` 成为核心术语。日志必须始终能追溯到 snapshot 和 element index。

## 6. IPC 协议

Named pipe：

```text
release: \\.\pipe\adh-session-{user-sid}
dev:     \\.\pipe\adh-dev-session-{user-sid}
```

请求外壳：

```json
{
  "id": "cmd_001",
  "protocol_version": "1",
  "method": "observe",
  "params": {
    "app": "notepad",
    "include_screenshot": true,
    "include_tree": true
  }
}
```

响应外壳：

```json
{
  "id": "cmd_001",
  "ok": true,
  "result": {},
  "error": null
}
```

协议约束：

- `AdhProtocol` DTO 是 CLI/MCP/daemon/driver 的唯一共享边界。
- UIA `IUIAutomationElement`、HWND raw structs、WGC objects 不进入 protocol。
- protocol version mismatch 返回 `protocol_mismatch`，由 CLI 给出 `next_action=start_daemon` 或 `next_action=restart_driver`。

## 7. Windows first usable 迁移顺序

当前仓库的 CLI 已有 macOS MVP，Windows 侧应按以下顺序落地：

1. 建立 `native/windows/ADH.Windows.sln`、`AdhProtocol` 和能返回 `status` 的最小 `adhd.exe`。
2. 实现 named pipe ACL：dev pipe 只允许当前 user SID，release pipe 允许当前 user SID 和 Administrators。
3. 新增 `adh/platforms/windows.py`，让 `adh dev doctor --json` 在 Windows 上走 daemon，而不是退出。
4. 加入 `AdhWindowsDriver` skeleton，支持 `driver.status`、`input.probe`、`capture.probe` 的 stub-to-real 过渡。
5. 实现 `launch/list-windows/focus`，以 Notepad 作为 S0 target。
6. 实现 `observe`：UIA tree + WGC/PrintWindow screenshot + snapshot artifact。
7. 实现 `click` 的 UIA Invoke rung 和 stale snapshot guard。
8. 实现 `type_text` 的 UIA ValuePattern rung。
9. 实现 explicit foreground `SendInput` rung，但默认 policy 禁止自动升级。
10. 打通 `adh dev smoke s0 --platform windows` 和 P0 Windows S1 cases。

完成第 1 到第 8 步后，才算 Windows M2 first usable 的最小闭环。

## 8. 不在本文展开的内容

- Windows 工具表、action path、诊断字段：见 `agent-computer-use-windows-platform-design.md`。
- background / foreground dispatch、silent-drop、坐标协议：见 `agent-computer-use-windows-dispatch-design.md`。
- Windows dev install、release packaging、smoke gate：见 `agent-computer-use-windows-dev-release-design.md`。
