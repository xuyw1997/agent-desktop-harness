# ADH 设计文档目录

日期：2026-07-15

本目录收纳 ADH Windows/macOS computer use CLI/MCP 的核心设计文档。

## 阅读顺序

1. `agent-computer-use-cli-project-design.md`
   - 主设计文档，只保留总体产品边界、核心架构、CLI/MCP/RPA 关系和关键决策。
2. `agent-computer-use-windows-implementation-plan.md`
   - Windows 唯一规范性实施计划；定义 Stage 1–13、backlog ID、crate/Python module、测试和 exit gate，Stage 13 为 agent-authored RPA。
3. `agent-computer-use-macos-platform-design.md`
   - macOS 端架构、`ADH.app` 权限主体、AX、ScreenCaptureKit、开发调试 practice。
4. `agent-computer-use-windows-platform-design.md`
   - Windows 端平台总览、工具表、action path、诊断字段和权限边界。
5. `agent-computer-use-windows-python-execution-design.md`
   - Windows Python code-first agent 入口、持久 cell、trusted worker、共享 SDK 与 Robot/RPA 联动。
6. `agent-computer-use-python-runtime-packaging-design.md`
   - Python 3.12 runtime 来源、trusted 执行模型、跨平台目录、正式/开发者渠道、SBOM 与更新 gate。
7. `agent-computer-use-windows-runtime-design.md`
   - Windows runtime 进程边界、`native/windows` 源码分层、daemon/driver/protocol 职责。
8. `agent-computer-use-windows-dispatch-design.md`
   - Windows background-first / foreground fallback、action rung、silent-drop 矩阵、坐标空间和 dispatch 日志。
9. `agent-computer-use-windows-single-runtime-design.md`
   - Windows 单 runtime identity、doctor/repair、canonical smoke、release artifacts、签名和 CI gate。
10. `agent-computer-use-progressive-disclosure-design.md`
   - Python code-first CLI/MCP 对等入口、无单动作 CLI、skill 渐进式披露和平台诊断分层。
11. `agent-computer-use-element-index-system-design.md`
   - `snapshot_id + element_index` 元素定位、tree line、日志详细信息、observe 截断和外部搜索工具方案。
12. `agent-computer-use-rpa-authoring-design.md`
   - Agent 像 coding agent 一样编写、validate、run、调试和打包 Robot/Python RPA；ADH 不从 session 自动生成业务代码。
13. `agent-computer-use-rpa-challenge-input-forms-design.md`
   - RPA Challenge Input Forms 的后续 showcase 设计；不阻塞 Stage 13 Alpha，定义 Excel、10 轮动态表单、等待、恢复和 100% Exit Gate。
14. `agent-computer-use-release-permission-playbook.md`
   - 发布渠道、签名公证、Homebrew/npm/curl、macOS TCC 授权与修复、release gate。
15. `agent-computer-use-smoke-cases.md`
   - machine-readable smoke registry、Python case runner、当前 S0/S1 case 和 CI gate。
16. `agent-computer-use-windows-codex-integration-resolution.md`
   - Windows Codex 真实任务暴露的 session、MCP、artifact、sandbox 和性能问题及收口合同。

## 专题实施清单

- `agent-computer-use-rpa-debugging-improvement-todo.md`
  - 当前有效的 RPA 调试效率改进清单，覆盖原始失败事件导航、UIA Observation、capture scope、validator、Skill 调试门槛和真实评测。
- `agent-computer-use-rpa-ocr-evaluation-todo.md`
  - 已过时，仅保留早期 OCR 评测和已完成工作的历史记录；后续实施以新的 RPA 调试效率清单为准。

## 旁路材料

- `../adh-release-scaffold/`
  - release、安装、权限 onboarding 的可拷贝模板。
- `../clawdcursor-windows-macos-diff.md`
  - ClawdCursor 在 Windows/macOS 上的差异调研。
- `../cua-windows-macos-diff.md`
  - CUA 在 Windows/macOS 上的差异调研。
- `../computer-use-harness/`
  - open-codex-computer-use 等项目对比材料。

## API Reference

- `../reference/computer-sdk-api.md`
  - `Computer` 逐方法签名、DTO、默认值、错误码、MCP schema 和 adapter 映射的规范性定义；若设计概述与 reference 冲突，以 reference 为准。
- `../reference/doctor-report-api.md`
  - 跨平台 `DoctorReport`、issues、`next_action`、安装渠道/根目录/runtime identity 和 `platform_details` 的规范性定义。
- `../reference/event-log-api.md`
  - event envelope、action child event、Python/Robot events、artifact references 和 agent RPA debugging evidence 的规范性定义。
- `../reference/robot-library-api.md`
  - Robot 固定 runner、keyword/session/error/event contract 的规范性定义。
