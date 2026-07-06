# ADH 设计文档目录

日期：2026-07-06

本目录收纳 ADH Windows/macOS computer use CLI/MCP 的核心设计文档。

## 阅读顺序

1. `agent-computer-use-cli-project-design.md`
   - 主设计文档，只保留总体产品边界、核心架构、CLI/MCP/RPA 关系和关键决策。
2. `agent-computer-use-macos-platform-design.md`
   - macOS 端架构、`ADH.app` 权限主体、AX、ScreenCaptureKit、开发调试 practice。
3. `agent-computer-use-windows-platform-design.md`
   - Windows 端架构、UIA、HWND、WGC、SendInput、driver 分层。
4. `agent-computer-use-progressive-disclosure-design.md`
   - MCP 小工具面、CLI 完整能力、skill 渐进式披露、P0/P1/P2 能力分层。
5. `agent-computer-use-element-index-system-design.md`
   - `snapshot_id + element_index` 元素定位、tree line、日志详细信息、observe 截断和外部搜索工具方案。
6. `agent-computer-use-release-permission-playbook.md`
   - 发布渠道、签名公证、Homebrew/npm/curl、macOS TCC 授权与修复、release gate。
7. `agent-computer-use-dev-smoke-cases.md`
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
