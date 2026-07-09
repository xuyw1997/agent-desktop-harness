# ADH 设计文档目录

日期：2026-07-06

本目录收纳 ADH Windows/macOS computer use CLI/MCP 的核心设计文档。

## 阅读顺序

1. `agent-computer-use-cli-project-design.md`
   - 主设计文档，只保留总体产品边界、核心架构、CLI/MCP/RPA 关系和关键决策。
2. `agent-computer-use-macos-platform-design.md`
   - macOS 端架构、`ADH.app` 权限主体、AX、ScreenCaptureKit、开发调试 practice。
3. `agent-computer-use-windows-platform-design.md`
   - Windows 端平台总览、工具表、action path、诊断字段和权限边界。
4. `agent-computer-use-windows-runtime-design.md`
   - Windows runtime 进程边界、`native/windows` 源码分层、daemon/driver/protocol 职责。
5. `agent-computer-use-windows-dispatch-design.md`
   - Windows background/foreground contract、action rung、silent-drop 矩阵、坐标空间和 dispatch 日志。
6. `agent-computer-use-windows-dev-release-design.md`
   - Windows dev identity、doctor/repair、S0/S1 smoke、release artifacts、签名和 CI gate。
7. `agent-computer-use-progressive-disclosure-design.md`
   - MCP 小工具面、CLI 完整能力、skill 渐进式披露、P0/P1/P2 能力分层。
8. `agent-computer-use-element-index-system-design.md`
   - `snapshot_id + element_index` 元素定位、tree line、日志详细信息、observe 截断和外部搜索工具方案。
9. `agent-computer-use-release-permission-playbook.md`
   - 发布渠道、签名公证、Homebrew/npm/curl、macOS TCC 授权与修复、release gate。
10. `agent-computer-use-dev-smoke-cases.md`
   - 开发期 S0/S1/S2 冒烟 case、通过标准和第一版优先级。

## 旁路材料

- `../adh-release-scaffold/`
  - release、安装、权限 onboarding 的可拷贝模板。
- `../clawdcursor-windows-macos-diff.md`
  - ClawdCursor 在 Windows/macOS 上的差异调研。
- `../cua-windows-macos-diff.md`
  - CUA 在 Windows/macOS 上的差异调研。
- `../computer-use-harness/`
  - open-codex-computer-use 等项目对比材料。
