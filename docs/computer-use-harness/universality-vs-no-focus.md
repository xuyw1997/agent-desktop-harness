# 通用性与 No-Focus 的平衡

这份文档讨论一个 macOS computer use harness 的核心产品取舍：

```text
怎样尽量操控任意 app，同时尽量不打扰用户？
```

## 1. 先承认一个硬约束

如果目标是：

```text
同一个 macOS 用户桌面
用户继续正常用电脑
agent 后台操控任意 app
```

这个目标无法 100% 实现。

原因不是某个项目做得不够好，而是 macOS 和 app 的输入模型决定了：很多 app 只接受真实用户输入路径，或者只在 frontmost/key window 状态下响应完整事件。

典型例子：

- 游戏、Blender、Unity、3D viewport。
- Canvas、WebGL、视频播放器。
- 自绘 UI。
- 某些 Electron/Chromium 页面。
- 安全敏感输入框。
- 依赖 user activation / key window / focus 的业务逻辑。

这些场景里，AX、CDP、public `postToPid`、SkyLight 都可能失败。最后最通用的仍然是 HID tap，也就是会移动真实鼠标键盘的路径。

所以要把目标改成：

```text
最大化自动化覆盖率，同时默认不打扰用户。
```

而不是：

```text
永远 no-focus 且操控任意 app。
```

## 2. 两个维度是天然张力

可以把派发方式放在二维坐标里：

```text
通用性最高：HID / 前台接管 / 隔离桌面
no-focus 最好：AX / CDP / postToPid / SkyLight
```

大致排序：

| 派发方式 | 通用性 | No-focus 能力 | 适用场景 |
| --- | --- | --- | --- |
| AXPress / AXSetValue | 中 | 强 | 原生控件、表单、按钮、菜单 |
| CDP / DOM | 中高，但限 Web | 强 | 浏览器、Electron、Web app |
| public `postToPid` | 中 | 中强 | 键盘、部分鼠标/滚动 |
| SkyLight per-pid | 中高 | 强 | Chromium 背景输入、非 AX pixel click |
| HID tap | 最高 | 弱 | 游戏、viewport、复杂拖拽、任意视觉 UI |
| VM / 隔离桌面里的 HID | 高 | 对主用户强 | 通用 agent 自动化 |

关键点：**HID 本身会抢电脑，但如果 HID 发生在隔离桌面里，就不会抢用户当前桌面。**

## 3. 推荐的三种运行模式

不要设计一个单一 executor。更好的方式是给 harness 三种 mode。

### Background Mode

默认模式，优先 no-focus。

派发顺序：

```text
AXPress
AXSetValue
CDP / WebKit inspector
SkyLight / postToPid keyboard
SkyLight / postToPid pixel click
```

特点：

- 不移动真实鼠标。
- 不切 frontmost app。
- 不 raise 目标窗口。
- 成功率不是最高，但用户体验最好。

适合：

- 普通办公 app。
- 表单填写。
- 设置面板。
- 浏览器/Electron 的结构化部分。

失败时，不应该偷偷降级到 HID，而应该返回：

```json
{
  "ok": false,
  "reason": "requires_foreground_takeover",
  "background_safe": false
}
```

### Isolated Control Mode

通用性优先，但不影响用户。

核心思想：

```text
不要强行在用户当前桌面 no-focus 操控任意 app；
给 agent 一个本机上的独立操作空间。
```

在这个模式里，agent 可以大胆使用：

```text
screenshot + HID mouse/keyboard
CGEventPost(kCGHIDEventTap)
usecomputer 类 executor
```

因为即使它“抢电脑”，抢的是 agent 自己的隔离桌面，不是用户正在用的主桌面。

适合：

- 追求最大 app 覆盖率。
- 任意 GUI app。
- 复杂视觉任务。
- benchmark / long-running task。

### Foreground Takeover Mode

显式接管当前用户桌面。

当 Background Mode 失败、也没有隔离环境时，agent 请求授权：

```text
这个操作需要前台接管：将移动鼠标、改变焦点、可能切换窗口。
是否允许 30 秒？
```

派发路径：

```text
activate app
move cursor
click/type/drag/scroll via HID
```

这类能力必须有，因为否则永远覆盖不了最难的 app。但它不能伪装成 no-focus。

## 4. 本地轻量 Isolated Control 方案

如果只能使用用户本地电脑资源，优先级建议如下。

### 方案 A：第二 macOS 用户 + Screen Sharing virtual display

这是最值得优先研究的轻量隔离方案。

模式：

```text
主用户：继续正常用电脑
agent 用户：通过 Screen Sharing / Remote Management 登录到另一个图形桌面
agent：在独立桌面里用 screenshot + HID 控制 app
```

Apple Remote Desktop 文档说明：如果用不同账号连接一台 Mac，可以选择连接到 virtual display；认证用户会看到自己的桌面，而当前本地用户可以继续使用电脑。

优点：

- 不需要安装完整 macOS VM。
- 不需要远程 Mac。
- 用的是同一台 Mac 的本地 CPU/GPU/磁盘。
- agent 可以在自己的图形 session 里使用真实鼠标键盘事件。
- 对主用户来说，基本不会抢鼠标焦点。
- 比纯 AX/no-focus 方案通用，因为 agent 可以前台接管自己的桌面。

缺点：

- agent 用户是另一个 macOS 用户。
- 文件、Keychain、TCC 权限、浏览器登录态、app 配置与主用户隔离。
- 很多 app 需要在 agent 用户里重新授权 Accessibility / Screen Recording。
- 有些 app 不允许多用户同时运行，或 license / 登录态会冲突。
- 它不是“同一个用户桌面里的 no-focus”，而是“另一个本地图形桌面里的前台控制”。

### 方案 B：专用显示器 / dummy display

模式：

```text
主显示器：用户用
副显示器 / 虚拟显示器：agent 用
```

优点：

- 简单。
- 不需要 VM。
- app 仍运行在当前用户里，能使用当前文件和登录态。

缺点：

- 不是真隔离。
- 真实鼠标还是同一个。
- 键盘 focus 仍是全局的。
- agent 点击/输入仍可能影响主用户。

适合实验、demo、用户暂时不操作电脑的场景，不适合作为强 no-focus 保证。

### 方案 C：独立浏览器 profile + CDP

如果目标主要是 Web app，这是最轻的隔离方式。

模式：

```text
agent 启动独立 Chrome profile
打开 remote-debugging-port
通过 CDP 控制页面
```

优点：

- 非常轻。
- 不抢鼠标键盘。
- 对 Web app 通用性不错。
- 状态隔离清楚。

缺点：

- 只适合 Web/Chromium/Electron/WebView。
- 不适合任意 macOS app。
- 需要单独登录 SaaS。

### 方案 D：macOS VM

macOS VM 通常指 Apple Silicon 上用 Apple Virtualization.framework 跑一个 macOS guest。

优点：

- 隔离最干净。
- agent 在 VM 里怎么动鼠标键盘都不影响宿主机。
- 对“任意 app + 高通用性”很好。

缺点：

- 不轻。
- 磁盘通常几十 GB 级别。
- 需要分配 RAM/CPU。
- 首次安装和权限配置麻烦。
- app/license/登录态要重新配置。

所以 VM 是强隔离高级模式，不是轻量首选。

## 5. 能不能同一个 macOS 用户开两个隔离 GUI session

通常不行，至少不是 macOS 官方稳定支持的模式。

Apple Remote Desktop / Screen Sharing 的常见行为是：

- 如果认证的是当前本地已登录用户，远程看到的是同一个桌面。
- 如果用不同用户认证，才可能进入 virtual display / 独立用户桌面。

也就是说：

```text
同一 Mac
同一个 macOS 用户
两个彼此隔离的 GUI session
同时访问同一份 Keychain / ~/Library / app 状态
```

这个目标基本不成立。

原因是一个 macOS 用户的 GUI session 绑定了大量单实例状态：

- `loginwindow`
- WindowServer session
- Dock / Finder / SystemUIServer
- Keychain unlock state
- `~/Library` app databases
- app sandbox container
- browser profile locks
- Photos library locks
- TCC 权限状态
- pasteboard / input method / accessibility session

如果同一用户同时开两个独立桌面，很多状态会冲突。比如同一个 Chrome profile、Photos Library、app container 同时被两个 GUI session 写入，风险很大。

所以 macOS 更倾向于：

```text
同一用户远程连接 -> 看/控制同一个桌面
不同用户远程连接 -> 独立桌面
```

## 6. 第二用户如何访问当前用户数据

如果采用第二用户作为 Isolated Control Mode，就要接受一个现实：

```text
想完全隔离，就不能无脑共享当前用户的全部状态。
```

推荐做 **Agent 用户 + 数据桥接**：

```text
主用户：保留真实数据和日常桌面
agent 用户：独立 Screen Sharing session，负责通用 HID 操作
数据桥：把需要处理的文件/任务/结果在两个用户之间传递
```

最简单的桥：

```text
/Users/Shared/AgentWorkspace
```

主用户把要处理的文件放进去，agent 用户在隔离 session 里打开、编辑、导出结果，再放回去。

更进一步：

- 给 agent 用户 ACL，只授权访问指定目录。
- 使用 APFS clone/copy 给 agent 用户临时处理副本。
- 主用户进程启动一个本地 broker service，只暴露任务所需文件。
- 不直接共享 `~/Library`、Keychain、浏览器 profile、Photos Library、Mail、Messages 等状态库。

不建议让 agent 用户直接读写整个主用户 Home：

- 安全边界变差。
- `~/Library` 下很多 app 数据不适合跨用户打开。
- Keychain、浏览器 profile、Photos library 不是普通文件夹。
- 两边并发访问容易破坏数据库或锁文件。

## 7. 如果必须使用当前用户登录态

有些场景确实必须使用当前用户状态，例如：

- 已登录微信、飞书、Slack。
- 当前用户 Chrome profile。
- Photos、Mail、Messages。
- 本地 app license。
- 私有 Keychain 凭据。

这时只有三类方案。

### Current User Background Mode

使用当前用户数据和登录态，优先 no-focus 派发：

```text
AX / CDP / postToPid / SkyLight
```

优点：

- 使用当前用户状态。
- 不一定打扰用户。

缺点：

- 通用性不够。
- 失败时不能保证任意 app 都能操作。

### Foreground Takeover

短时间显式接管当前桌面。

优点：

- 最通用。
- 能使用当前用户所有 app 状态。

缺点：

- 会抢电脑。
- 必须有用户授权和超时机制。

### 登录态迁移到 agent 用户

例如给 agent 用户单独登录同一个 SaaS，或给它独立 Chrome profile。

优点：

- 可隔离。
- 可用 HID。

缺点：

- 要重新配置。
- 很多本地 app 数据不能无脑迁移。
- 账号、license、安全策略可能不允许。

## 8. 推荐产品策略

不要把 harness 做成“一个按钮，一个 executor”。建议做成 policy router：

```text
Observation:
AX tree + screenshot + window list + optional DOM

Dispatch:
AX / CDP / postToPid / SkyLight / HID

Policy:
background-first
isolated-HID second
foreground-takeover last
```

动作 fallback 不应该是：

```text
AX 失败 -> HID
```

而应该是：

```text
AX 失败
-> CDP/WebKit 是否可用？
-> postToPid/SkyLight 是否可用？
-> 当前是否在 isolated mode？
   -> 是：允许 HID
   -> 否：返回 requires_foreground_takeover
```

也就是说，HID fallback 不是单纯技术 fallback，而是策略 fallback。它取决于当前运行环境和用户授权。

## 9. 最终建议

如果你要做一个真正实用的 macOS computer use harness，我建议把产品目标写成：

```text
最大化自动化覆盖率，同时默认不打扰用户。
```

对应模式：

```text
Current User Mode:
使用当前用户数据和登录态。
优先 no-focus 派发。
失败时请求 foreground takeover。

Isolated User Mode:
使用 agent 用户的独立桌面。
可以大胆用 HID，通用性高。
通过 /Users/Shared/AgentWorkspace 交换文件。

Web Isolated Mode:
使用独立 browser profile + CDP。
轻量、高效、不抢鼠标键盘，但只覆盖 Web。
```

一句话：

```text
通用性靠 HID，no-focus 靠后台派发；
想两者兼得，关键不是找到一种神奇派发方式，
而是给 HID 一个隔离环境，并给当前用户模式一个明确授权边界。
```

