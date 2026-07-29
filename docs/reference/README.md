# ADH Reference 文档

本目录存放实现必须遵守的公共 contract。设计文档解释架构和取舍；reference 文档定义调用方可以依赖的 API、DTO、默认值和错误语义。

- `computer-sdk-api.md`
  - `adh.sdk.Computer`、Python execution session、`CellRequest` / `CellResult`、MCP execution tools、错误码和 adapter 映射。
- `doctor-report-api.md`
  - 跨平台 `DoctorReport`、安装身份、issues、`next_action` 和 `platform_details`。
- `windows-stage2-runtime.md`
  - Windows Stage 2 原生 daemon/driver、单一 pipe identity、生命周期与诊断路径。
- `windows-stage3-runtime.md`
  - Windows Stage 3 observe、snapshot、artifact 和真实 Notepad integration gate。
- `event-log-api.md`
  - canonical event envelope、Python cell/action/Robot events、artifact references 和 RPA consumer contract。
- `robot-library-api.md`
  - ADH 固定 Robot runner、keyword 参数/返回值、session lifecycle、错误映射和 event contract。
