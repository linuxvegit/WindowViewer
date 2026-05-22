# WindowViewer — 常驻窗口切换面板 · 设计文档

**日期**: 2026-05-22
**位置**: `Q:\src\WindowViewer`
**状态**: 设计阶段（待 implementation plan）

---

## 1. Context

用户有双显示器配置，希望在副屏放一个**常驻**的窗口列表面板，可以：

- 实时看到主屏（及其他显示器）上所有打开的窗口（标题 + 图标）
- 点击列表项把目标窗口拉到前台（鼠标光标不动）
- 把窗口跨显示器移动
- 关闭 / 最小化 / 最大化窗口
- 按标题模糊搜索
- 通过黑名单排除某些窗口
- 开机自启

和 Windows 自带的 Task View / Alt+Tab 类似，但**关键差异是常驻不自动关闭** —— 用户不需要每次按快捷键，面板始终在副屏上可见。

调研过 GitHub 上的同类项目（zVirtualDesktop / Stage Manager / FastWindowSwitcher / AltTaber / cmdtab 等），要么是弹出式（按键触发），要么停止维护，要么不支持多显示器移动窗口 —— 没有现成方案匹配这个需求，所以从头写。

---

## 2. 关键决策汇总

### 2.1 主决策表（"目录页"）

| # | 决策点 | 选择 |
|---|--------|------|
| 1 | 技术栈 | Tauri 2 + Rust（后端）+ 原生 HTML/CSS/JS（前端）。见 ADR-0001 |
| 2 | 并发模型 | 单进程 + 专属 Win32 STA worker thread + **Supervisor 自动重启**。见 ADR-0002、§8.2 |
| 3 | 窗口范围 | `UserWindow`（§5.1）：用户可能想切的顶层窗口；含 UWP 真实进程识别；排除本进程 `OwnWindow`；**不**等同 Windows 任务栏 |
| 4 | Panel 形态 | 普通窗口、Windows 系统装饰、`skipTaskbar: true`、可 resize（280–720 宽）；可选 Always-on-Top（默认关）。§6.5 |
| 5 | 激活行为 | 三层 fallback：`SetForegroundWindow` → AttachThreadInput → `FlashWindowEx` + UI 列表项脉冲。鼠标光标永远不动。§5.4 |
| 6 | 自动刷新 | WinEventHook 完整事件集（§4.4）+ 系统事件订阅 + 60s 兜底轮询（§4.5）+ NAMECHANGE 单 HWND 1s 节流 |
| 7 | 列表顺序 | Sticky Z-order（§6.3）：初次按 Z-order；之后 diff 保持位置；F5 重置 |
| 8 | 搜索 | Subsequence fuzzy（`fuzzy-matcher::SkimMatcherV2`）+ 多 token AND；标题 + 进程名。§6.4 |
| 9 | 关闭按钮 | `[×] / Alt+F4` 拦截到 hide；退出仅走 Tray → Exit。§10.2 |
| 10 | 配置位置 | `%LOCALAPPDATA%\WindowViewer\config.json` |
| 11 | 测试策略 | 纯逻辑模块单元覆盖 + 手动 GUI 清单；不做 E2E。§9.0 |

### 2.2 次级决策索引

读细节时定位用：

- **图标懒加载** + `(hwnd, exe_path)` 复合 key 缓存 → §5.5
- **跨显示器移动**含最大化处理 + 移动后 Activate → §5.3
- **UWP 真实进程识别**（不在 host blacklist） → §5.2 + §7
- **Blacklist** OR 语义 / globset / process 不敏感 / class 敏感 → §5.1 + §7
- **Panel 生命周期**（懒创建、`--minimized` 不创建、拦截关闭）→ §10.2
- **Tray 交互**（左键 toggle、右键菜单、双击无） → §10.3
- **Panel 位置自愈**（屏拔了不丢配置）→ §10.4
- **首次启动引导**（close-to-tray 提示、Win11 溢出抽屉指引）→ §10.5
- **第二实例处理**（`tauri-plugin-single-instance`）→ §10.5
- **多显示器分组**（阈值 + Panel 所在屏优先）→ §6.3
- **AppError + Worker Supervisor**（timeout、retry、3 次/60s fatal）→ §8

---

## 3. 架构概览

### 3.1 进程 / 线程模型

```
                           WindowViewer.exe (单进程)
   ┌────────────────────────────────────────────────────────────┐
   │   Tauri Main Thread (Tokio runtime + WebView)                │
   │   ┌──────────────────────────────────────────────────┐       │
   │   │  WebView2 (HTML/CSS/JS UI)                       │       │
   │   │   ↕  invoke / emit                               │       │
   │   │  #[tauri::command] 函数 (薄薄的代理层)            │       │
   │   └──────────────────┬───────────────────────────────┘       │
   │                       │ mpsc<WorkerCmd>                       │
   │                       ▼                                       │
   │   ┌──────────────────────────────────────────────────┐       │
   │   │  Win32 STA Worker Thread (专属、串行)             │       │
   │   │   ├─ 启动: CoInitializeEx(STA)                    │       │
   │   │   ├─ SetWinEventHook(完整事件集详见 §4.4)│       │
   │   │   ├─ 自定义消息队列 (PostThreadMessage)            │       │
   │   │   └─ GetMessage 循环:                              │       │
   │   │       ├─ WM_HOOK_EVENT → 节流+debounce → emit     │       │
   │   │       └─ WM_USER_CMD   → 执行 → oneshot 返回      │       │
   │   │   State (无锁单线程独占):                         │       │
   │   │     - icon_cache (LRU), namechange_throttle, own_pid  │       │
   │   └──────────────────────────────────────────────────┘       │
   │   Tray Icon (Tauri 内建模块管理)                              │
   └────────────────────────────────────────────────────────────┘
```

**核心设计要点**：
- 主线程：纯 UI 和 IPC，不直接调任何 Win32 API
- Win32 STA 线程：所有 EnumWindows / SetForegroundWindow / 图标提取 / COM 调用都在这里串行执行
- UI → Worker：`tokio::sync::mpsc::Sender<WorkerCmd>`，每条命令携带 `oneshot::Sender<Result>` 用于返回
- Worker → UI：通过 `tauri::AppHandle::emit()` 推送事件
- Worker 消息循环用原生 `GetMessage`（Tokio 不能跑 Win32 消息泵），命令传递通过 `PostThreadMessage(WM_USER_CMD)` 把 `Box<WorkerCmd>` 塞进 lparam

### 3.2 模块 / 文件结构

```
Q:\src\WindowViewer\
├── .gitignore
├── README.md
├── package.json
├── docs/superpowers/specs/
│   └── 2026-05-22-windowviewer-design.md
├── src/                        # 前端
│   ├── index.html              # Panel
│   ├── settings.html           # 设置子窗口
│   ├── styles/{common.css, panel.css}
│   └── scripts/
│       ├── main.js             # 列表/网格渲染 + 搜索 + IPC
│       ├── settings.js
│       ├── ipc.js              # invoke/listen 包装
│       └── context-menu.js
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── build.rs
    ├── icons/
    ├── capabilities/default.json
    └── src/
        ├── main.rs             # tauri::Builder + 启动 worker + 注册 tray
        ├── worker/             # Win32 STA worker（有状态协调层）
        │   ├── mod.rs          # spawn_worker() → (Sender, JoinHandle)
        │   ├── thread.rs       # Win32 消息泵 + COM 初始化
        │   ├── commands.rs     # WorkerCmd enum + 处理函数
        │   ├── hook.rs         # SetWinEventHook 注册 + 回调
        │   ├── throttle.rs     # NAMECHANGE 节流 + debounce
        │   └── state.rs        # WorkerState struct
        ├── win32/              # 纯函数 Win32 包装（可单元测试）
        │   ├── mod.rs
        │   ├── enumerate.rs    # EnumWindows
        │   ├── window_ops.rs   # activate/close/minimize/maximize
        │   ├── icon.rs         # 图标提取 → PNG
        │   ├── monitor.rs      # EnumDisplayMonitors
        │   ├── move_window.rs  # 跨显示器移动
        │   └── filters.rs      # is_user_window（核心，重点测试）
        ├── ipc/                # Tauri command 层（薄代理）
        │   └── commands.rs     # #[tauri::command] 集中处
        ├── config/
        │   ├── schema.rs       # Config struct + serde
        │   └── store.rs        # 读写 JSON
        ├── autostart.rs        # 注册表 Run 键
        ├── tray.rs             # 系统托盘
        ├── window_persist.rs   # Panel move/resize → config
        └── error.rs            # AppError + thiserror
```

---

## 4. 数据流和 IPC 协议

### 4.1 核心数据类型

```rust
#[derive(Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: i64,               // HWND as i64 (< 2^53 安全)
    pub title: String,
    pub process_name: String,
    pub process_path: String,
    pub monitor_id: i64,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_uwp: bool,
    // 图标走懒加载，UI 端用 GetIcon 命令按需取（详见 §5.5）
}

#[derive(Clone, Serialize)]
pub struct MonitorInfo {
    pub id: i64,
    pub name: String,
    pub is_primary: bool,
    pub work_area: Rect,
}

#[derive(Clone, Serialize)]
pub struct Rect { pub x: i32, pub y: i32, pub width: i32, pub height: i32 }
```

### 4.2 UI → Worker 命令

```rust
pub enum WorkerCmd {
    ListWindows      { reply: oneshot::Sender<Result<Vec<WindowInfo>>> },
    ListMonitors     { reply: oneshot::Sender<Result<Vec<MonitorInfo>>> },
    Activate         { hwnd: isize, reply: oneshot::Sender<Result<()>> },
    Close            { hwnd: isize, reply: oneshot::Sender<Result<()>> },
    Minimize         { hwnd: isize, reply: oneshot::Sender<Result<()>> },
    Maximize         { hwnd: isize, reply: oneshot::Sender<Result<()>> },
    Restore          { hwnd: isize, reply: oneshot::Sender<Result<()>> },
    MoveToMonitor    { hwnd: isize, monitor_id: i64, reply: oneshot::Sender<Result<()>> },
    GetIcon          { hwnd: isize, reply: oneshot::Sender<Result<Option<String>>> },
    ReloadConfig     { config: Config, reply: oneshot::Sender<Result<()>> },
    Shutdown,
}
```

### 4.3 Worker → UI 事件

| 事件名 | 触发 | Payload |
|--------|------|---------|
| `windows-changed` | hook + debounce 100ms | `Vec<WindowInfo>` (全量) |
| `monitors-changed` | EVENT_SYSTEM_DISPLAYSETTINGSCHANGE | `Vec<MonitorInfo>` |
| `config-changed` | 外部修改配置文件（可选） | `Config` |
| `error` | worker 内部异常 | `{ code, message }` |

**为什么用全量而非增量**：UI 直接 replace state，无合并逻辑；50 窗口 × ~200 字节 metadata，图标走独立懒加载（§5.5），节流后 < 10Hz，metadata 传输上限 ~10KB/s。

### 4.4 节流和 debounce

**Hook 事件订阅清单（权威）**：

| 事件 | 处理路径 |
|------|----------|
| `EVENT_OBJECT_CREATE` | dirty=true → 100ms debounce |
| `EVENT_OBJECT_DESTROY` | 同上 |
| `EVENT_OBJECT_SHOW` / `EVENT_OBJECT_HIDE` | 同上 |
| `EVENT_SYSTEM_FOREGROUND` | 同上（同时用于跟踪当前前台窗口） |
| `EVENT_SYSTEM_MINIMIZESTART` / `EVENT_SYSTEM_MINIMIZEEND` | 同上（保证最小化状态变化能立刻反映到列表） |
| `EVENT_OBJECT_CLOAKED` / `EVENT_OBJECT_UNCLOAKED` | 同上（虚拟桌面切换时窗口集合会变） |
| `EVENT_OBJECT_NAMECHANGE` | 单 HWND 1s 节流（详见下方） |

**显式不监听**：`EVENT_OBJECT_LOCATIONCHANGE`（触发频率极高，得不偿失）。最大化/还原状态变化通过下次 hook 事件或兜底轮询被动刷新，可接受小延迟。

```
收到 hook 事件:
  CREATE/DESTROY/SHOW/HIDE/FOREGROUND/MINIMIZESTART/MINIMIZEEND/CLOAKED/UNCLOAKED:
    → dirty = true
    → 启动/重置 100ms debounce timer

  NAMECHANGE(hwnd):
    → 查 throttle_map[hwnd] 上次 emit 时间
    → if now - last < 1000ms:
        → pending_namechange.insert(hwnd)
        → 启动 1s 后 throttle flush timer
      else:
        → dirty = true（走 debounce 路径）

100ms debounce timer fires:
  → EnumWindows + 过滤
  → 每个 WindowInfo 查 icon_cache，未命中提取图标
  → emit("windows-changed", list)
  → 更新 throttle_map
```

### 4.5 兜底刷新（hook 漏触发的双保险）

WinEventHook 在 RDP 切换、用户切换、Explorer.exe 崩溃恢复、AV/EDR 拦截等场景已知会漏事件。两层兜底：

1. **系统事件订阅**（精准）：监听 `WTS_SESSION_CHANGE`、`WM_DISPLAYCHANGE`、`WM_DEVICECHANGE`，触发时强制走一次 debounce 路径。
2. **常态轮询**（粗粒度安全网）：默认每 60s 一次 EnumWindows，差分对比缓存的窗口列表；只有真正变化时才 emit。CPU 成本可忽略，但保证最长 60s 内列表自愈。
3. **手动**：UI「⟳」按钮 / F5 → 强制刷新，跳过 debounce。

轮询间隔在 config 里暴露（`fallback_poll_interval_ms`，默认 60000，最低 5000 防滥用）。

---

## 5. 关键算法

### 5.1 `is_user_window` 判定（核心过滤）

参考 Raymond Chen 的 alt-tab 规则，加上 cloak 过滤、blacklist、以及排除本进程窗口（`Panel`/`SettingsWindow` 等 `OwnWindow`）：

```rust
pub fn is_user_window(
    attrs: &WindowAttrs,
    blacklist: &Blacklist,
    own_pid: u32,
) -> bool {
    if attrs.pid == own_pid { return false; }      // 排除 OwnWindow
    if !attrs.is_visible { return false; }
    if attrs.title.is_empty() { return false; }
    if attrs.is_cloaked { return false; }
    // OR 语义：process_name 或 class_name 任一命中黑名单即排除
    if blacklist.matches(&attrs.process_name, &attrs.class_name) { return false; }

    if (attrs.ex_style & WS_EX_APPWINDOW) != 0 { return true; }
    if (attrs.ex_style & WS_EX_TOOLWINDOW) != 0 { return false; }
    if attrs.owner_hwnd != 0 { return false; }
    true
}
```

**Blacklist 匹配语义**（写进代码注释 + 单测）：
- **OR**：进程名 _或_ 类名命中任一条 → 排除。
- **统一 glob 引擎**：所有条目走 `globset` crate。不带通配符的条目退化为字符串相等。
- **`process_names` 大小写不敏感**（Windows 进程名本身不敏感）。
- **`class_names` 大小写敏感**（尊重 Win32 class 名语义）。

### 5.2 UWP 应用真实进程识别

UWP 窗口的 PID 是 `ApplicationFrameHost.exe`，但其子窗口里有 class = `Windows.UI.Core.CoreWindow` 的窗口属于真正的 UWP 进程。`EnumChildWindows` 找到它，用其 PID 拿真实进程名（"Calculator.exe" 而非 host）。`is_uwp` 标记，图标提取走 AppX manifest 路径。

### 5.3 跨显示器移动（含最大化处理）

```
1. 记录 was_maximized / was_minimized
2. 如果最大化或最小化：ShowWindow(SW_RESTORE)
3. 取还原后的 WindowRect 尺寸
4. 目标位置 = 目标显示器 work_area 居中（窗口过大时收缩到工作区）
5. SetWindowPos(NOZORDER | NOACTIVATE)
6. 如果原来最大化：ShowWindow(SW_MAXIMIZE)
   （最小化的窗口已经被还原 —— 用户既然移动它，明显想看见）
7. Activate 目标窗口（见 §5.4）—— 用户从面板触发移动几乎一定想立即使用它
```

**DPI 提示**：manifest 声明 PerMonitorV2，避免不同 DPI 屏间坐标偏差。

### 5.4 可靠激活窗口（三层渐进 fallback）

```rust
// 主路径
if is_iconic(hwnd) { ShowWindow(hwnd, SW_RESTORE); }
if SetForegroundWindow(hwnd) && GetForegroundWindow() == hwnd {
    return Ok(ActivateResult::Succeeded);
}

// Fallback A: AttachThreadInput trick（对付前台锁）
let cur = GetCurrentThreadId();
let tgt = GetWindowThreadProcessId(hwnd);
if cur != tgt {
    AttachThreadInput(cur, tgt, TRUE);
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    AttachThreadInput(cur, tgt, FALSE);
}
if GetForegroundWindow() == hwnd { return Ok(ActivateResult::Succeeded); }

// 目标 HWND 已经不存在 → 让上层去刷新
if !IsWindow(hwnd) { return Err(WindowGone { hwnd }); }

// Fallback B: 闪烁任务栏图标 + UI 端做列表项视觉脉冲
FlashWindowEx(&FLASHWINFO { hwnd, dwFlags: FLASHW_TRAY, uCount: 3, dwTimeout: 0, .. });
return Ok(ActivateResult::Deferred);  // 不是错误,UI 收到后做 pulse 提示
```

**设计要点**：
- `ActivationFailed` 作为错误类型**取消**。`activate` 永远要么返回 `Succeeded` / `Deferred`，要么返回 `WindowGone`。
- `Deferred` 不弹 toast。Worker 通过事件通知 UI 把对应列表项做一次 0.5s 的视觉脉冲（"我尝试了"），用户看见任务栏闪烁就懂了。
- 这是 Windows 自己处理"后台进程请求前台"的对话语言（FlashWindowEx 就是为此设计的），所以不需要再教用户"按 Alt+Tab"。

### 5.5 图标提取（懒加载 + 回退链）

**协议**：`windows-changed` 事件**不**携带图标。UI 渲染列表时，对每个未在前端缓存的 HWND 发 `GetIcon { hwnd }` 命令拉取。前端按 HWND 缓存 PNG，下次刷新若 HWND 已在缓存里就直接用。

**提取回退链**（worker 侧）：
```
非 UWP:
  1. WM_GETICON ICON_BIG → ICON_SMALL2 → ICON_SMALL
  2. GetClassLongPtr(GCL_HICON / GCL_HICONSM)
  3. ExtractIconEx(exe_path, 0)
UWP（MVP 阶段）:
  与非 UWP 走同一回退链（CoreWindow 通常能拿到合理的图标）。
  AppX manifest 解析推迟到 §11 Phase 9，与 DWM Thumbnail 一起做。
全失败: 返回 None（UI 用默认占位）
```

**尺寸策略**：worker 尽可能提取大图标（32×32 或更大），转 PNG 一次。UI 用 CSS 缩放到列表用的 24/32、网格用的 64。不在 worker 端按尺寸预缩放。

**Worker 端缓存（GetIcon 命令的快路径）**：
- LRU 上限 500 项
- 主缓存 key：`(hwnd, exe_path)` —— **复合 key 防 HWND 复用**（旧 Chrome 的 HWND 被回收给新 Notepad 时不会串图）
- 二级回退缓存 key：`exe_path` —— 同进程新窗口可命中
- 收到 `EVENT_OBJECT_DESTROY` 时主动删该 HWND 的条目（及时回收，但复合 key 是兜底）

---

## 6. UI 设计

### 6.1 Panel 布局（暗色主题，约 360–480 px 宽）

```
┌──────────────────────────────────────────┐
│ [搜索框........] [☰▦] [⟳] [⚙]          │ ← 顶部工具栏
├──────────────────────────────────────────┤
│ MONITOR 1 · 主屏                          │ ← 分组标签（可选）
│ ┌──┐                                       │
│ │C │ Brainstorming - Chrome   _ ⛶ ✕      │ ← 列表项（hover 显示快捷按钮）
│ │  │ chrome.exe                            │
│ └──┘                                       │
│ ┌──┐                                       │
│ │VS│ main.rs - VS Code         _ ⛶ ✕     │ ← active 高亮
│ └──┘                                       │
│ ┌──┐                                       │
│ │N │ notes.md [最小化]                    │ ← 半透明
│ └──┘                                       │
│                                            │
│ MONITOR 2 · 副屏                          │
│ ┌──┐                                       │
│ │T │ Terminal                              │
│ └──┘                                       │
├──────────────────────────────────────────┤
│ 4 windows · 2 monitors · v0.1.0          │ ← 底部状态栏
└──────────────────────────────────────────┘
```

**网格视图**（用户切换至 ▦）：
- 2 列卡片
- 每张含 64×64 大图标 + 渐变背景（MVP）/ DWM Thumbnail（后续）
- 标题 + 进程名在卡片下方
- 右上角 hover 露出 _ ⛶ ✕
- 最小化卡片半透明

### 6.2 交互

**条目视觉状态**（覆盖前面 ASCII 注释未细化的部分）：
- **Normal**：背景透明，标题白色（#e6e6e6）
- **Hover**：背景 #2a2a32，右侧露出 _ ⛶ ✕ 快捷按钮
- **Active（当前选中，键盘导航用）**：左侧 2px 亮色边条 + 背景 #2a2a32
- **最小化**：opacity 0.55，标题后追加 `[min]` 标记（ASCII 图里写 `[最小化]` 只是示意）
- **最大化**：标题后追加 `[max]` 标记

| 操作 | 行为 |
|------|------|
| 左键单击条目 | 激活目标窗口（仅置顶，鼠标不动） |
| 右键条目 | 弹出菜单：激活 / 最小化 / 最大化-还原 / 移到显示器 N / 关闭 |
| Hover 条目 | 右侧露出 _ ⛶ ✕ 快捷按钮 |
| 搜索框 | 实时模糊过滤（标题 + 进程名，不区分大小写） |
| ↑↓ | 列表导航 |
| Enter | 激活当前选中条目 |
| Esc | 清空搜索 |
| Ctrl+F | 聚焦搜索框 |
| F5 | 强制刷新 + 重置列表顺序为当前 Z-order（见 §6.3） |
| 视图切换 [☰▦] | 切换列表/网格，记忆到配置 |
| 显示器分组 | 多于 `group_threshold`（默认 10）个窗口且多显示器时启用 |

### 6.3 列表排序与分组（Sticky Z-order）

UI 端维护稳定的位置列表 `displayed_hwnds: Vec<HWND>`，让用户的位置记忆不被频繁打断。

**初始填充**：按 worker 返回的 `EnumWindows` 顺序（即 Z-order，最近用的在顶）。

**收到 `windows-changed` 时做 diff**：
- 新增 HWND → **prepend 到列表顶部**（最新的在最上,符合 MRU 直觉;EnumWindows 按 Z-order 返回,所以最顶的新窗口领先）
- 消失 HWND → 从列表移除
- 已有 HWND → **位置不变**

**键盘默认选中**：第一项（即初始 Z-order 顶，等同于"切回上一个窗口"的语义）。

**F5 强制刷新**：除了刷新数据，还把 `displayed_hwnds` 重置为当前 Z-order —— 给用户一个"重新洗牌"的逃生口。

**分组（多显示器 + 窗口数 ≥ `group_threshold`）**：
- 分组顺序：Panel 所在显示器 → 主显示器 → 其它按 monitor_id 数字升序
- 每个分组内同样按 sticky Z-order 规则
- 单显示器或窗口数少于阈值时不分组，整体一个扁平列表

### 6.4 搜索

**引擎**：`fuzzy-matcher` crate（`SkimMatcherV2`），subsequence 匹配 + 评分（连续命中、词首、大小写命中加权）。

**字段**：`title` + `process_name` 拼接为一个字符串作为搜索目标。不搜路径，不搜 class name。

**多 token**：输入按空格切 token，**AND** 语义——每个 token 都必须在拼接串里命中（VS Code / IntelliJ 风格）。例：`"chrome github"` 匹配标题里同时含 chrome 与 github 的窗口。

**大小写**：不敏感。

**CJK / Unicode**：按 codepoint 匹配；中文等没有 subsequence 直觉的语言退化为 substring，可接受。

**与 §6.3 sticky 的关系**：
- 搜索框非空 → 列表按 fuzzy 评分降序排序，sticky 顺序暂停；评分相同回退到 sticky 顺序作为 tie-breaker。
- 搜索框清空 → 立即恢复 sticky 顺序，默认选中第一项。
- ↑↓ 在搜索结果里同样工作；Enter 激活当前选中（默认是评分最高那项）。
- Esc 清空搜索（已在 §6.2 表格中规定）。

**性能**：最多几百个窗口，每次 keystroke 全量重排在 µs 级，不需要 debounce 搜索输入。

### 6.5 Panel 窗口装饰

`tauri.conf.json` 中 Panel 窗口的关键设置：

| 属性 | 值 | 理由 |
|------|----|------|
| `decorations` | `true` | 复用 Windows 标准标题栏（拖动 / 双击最大化 / 系统阴影 / Win11 圆角全部免费），节省 Phase 1 实现成本。`[×]` 已在 §10.5 拦截。Phase 8 可考虑自定义。 |
| `skipTaskbar` | `true` | Panel 是常驻工具，**不**在任务栏出现、**不**进入 Alt+Tab。入口统一走 Tray。 |
| `resizable` | `true` | 允许用户按使用习惯调整。 |
| `minWidth` | `280` | 再窄列表不可读。 |
| `maxWidth` | `720` | 再宽空间浪费、视觉空。 |
| `minHeight` | `200` | 保证至少能看到几行列表项。 |
| `alwaysOnTop` | 跟随 `config.always_on_top`（默认 `false`） | 多显示器场景下副屏不需要置顶；单屏用户在 Settings 中开启，首次引导横幅末尾会提示这个能力。 |

SettingsWindow 走 Tauri 默认装饰，无需特殊处理（瞬时窗口）。

### 6.6 SettingsWindow（独立 settings.html）

字段：
- 黑名单（进程名 + 类名，支持 glob 如 `Application*Host.exe`）
- 开机自启（toggle）
- Always-on-Top（toggle，默认关闭）
- 刷新策略（debounce ms / 节流阈值，给高级用户调）
- 视图默认（列表 / 网格）
- 显示器分组阈值

---

## 7. 配置 Schema

`%LOCALAPPDATA%\WindowViewer\config.json`：

```json
{
  "version": 1,
  "blacklist": {
    "process_names": ["TextInputHost.exe"],
    "class_names": ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "IME", "MSCTFIME UI"]
  },
  "panel_bounds": null,
  "view_mode": "list",
  "always_on_top": false,
  "auto_start": false,
  "refresh_debounce_ms": 100,
  "namechange_throttle_ms": 1000,
  "fallback_poll_interval_ms": 60000,
  "command_timeout_ms": 3000,
  "group_by_monitor": true,
  "group_threshold": 10,
  "close_to_tray_hint_shown": false,
  "first_run_banner_dismissed": false
}
```

**容错**：未知字段忽略；缺字段用默认值补齐；解析失败 → 备份原文件为 `.corrupt-<ts>` → 用默认值启动 → 托盘弹气泡通知。

**首次启动默认值**：`panel_bounds = null` → 程序检测到 null 后取主显示器工作区右下角放置一个 400×900 面板，并在用户首次拖动 / 调整大小后持久化具体坐标。这样不会出现把面板默认放到不存在的显示器上的情况。

**UWP 与 blacklist 关系（重要）**：默认 blacklist **不包含 `ApplicationFrameHost.exe`**——因为 `is_user_window` 过滤之前会对 UWP 窗口先做"真实进程识别"（见 §5.2），把 `process_name` 替换成真正的 UWP 应用名（如 `Calculator.exe`）。如果把 host 加入 blacklist，会在替换后仍然以 host 名匹配，导致所有 UWP 应用被错杀。如果用户希望某类 UWP 应用不显示，应该在 blacklist 里写真实的 UWP 进程名。

---

## 8. 错误处理 与 Worker Supervisor

### 8.1 AppError

```rust
pub enum AppError {
    WindowGone { hwnd },          // UI 移除该项触发刷新
    CloseFailed,                  // UI toast
    MonitorGone { id },           // UI 触发 monitors-changed 刷新
    IconExtractFailed(String),    // 静默回退默认图标
    ConfigCorrupt(String),        // 启动时处理，托盘气泡
    ConfigWriteFailed(io::Error),
    Win32Error(u32, String),
}

// Activate 不返回错误（除 WindowGone），而是返回状态
pub enum ActivateResult { Succeeded, Deferred }  // Deferred → UI 做列表项脉冲
```

`WorkerChannelClosed` / `WorkerTimeout` 已从 `AppError` 移除——它们是 supervisor 的内部状态（§8.2），不直接抛给 UI。

### 8.2 Worker Supervisor

主线程承担 supervisor 角色，对 Worker 线程做"OTP 风格"的监督：

```
spawn_worker() → (Sender, JoinHandle)

UI 命令到达主线程：
  send 到 worker channel
  await oneshot reply，timeout = config.command_timeout_ms (默认 3000ms)

  timeout 第一次 → 同一命令重发一次（worker 可能只是慢）
  timeout 第二次 → 视同崩溃 → restart_worker()
  SendError（channel 已 drop） → restart_worker()

restart_worker():
  log 崩溃栈和最近一条命令（tracing）
  在 60s 滑动窗口内记 restart_count += 1
  if restart_count > 3:
    emit("worker-fatal") → UI 强制 show Panel + modal "WindowViewer 内部出错，请重启"
    停止接受新命令
  else:
    spawn 新 worker（自动重注册所有 hook、重新 CoInitialize STA）
    emit("worker-restarted") → UI 顶部显示 5s 横幅 "窗口监听已恢复"
    继续接受命令
```

**为什么自动重启而不是要求用户操作**：worker 崩溃 99% 是某次 Win32 调用遇到边缘 case 抛 panic，重启后状态干净就好了。让用户去任务管理器找进程重启是糟糕的体验。

**3 次/60s 上限**：防止无限循环重启吃 CPU。生产中只要重启 ≥ 1 次就值得通过 tracing 日志调查根因。

**日志**：`tracing` + 滚动文件写到 `%LOCALAPPDATA%\WindowViewer\logs\windowviewer.log`，保留 7 天。Debug build 同时 stderr。每次 restart 单独标记 `worker_restart_id` 便于排查。

跨 IPC 边界统一 `From<AppError> for String`。

---

## 9. 测试策略

### 9.0 覆盖范围与 CLAUDE.md "80%" 规则的对齐

WindowViewer 是 Win32 GUI 工具，机械追求全代码 80% 覆盖不现实（hook 回调、`SetForegroundWindow` 行为依赖系统状态、COM 调用副作用不可预测）。**覆盖率仅以纯逻辑模块为分母**：

- `win32/filters.rs`（`is_user_window`）
- `config/`（schema、序列化、glob 匹配）
- `worker/throttle.rs`、`worker/diff.rs`、`worker/supervisor.rs`
- `win32/move_window.rs` 中的坐标计算纯函数版本

不计入覆盖率分母（通过 §9.3 手动清单覆盖）：
- `worker/thread.rs`、`worker/hook.rs` 的 Win32 消息泵与 hook 回调
- `win32/window_ops.rs`、`win32/icon.rs`、`win32/enumerate.rs` 的真实 Win32/COM 调用层
- 前端 UI（HTML/CSS/JS）的视觉与交互

这个范围在规格里明示，避免后续 PR 因 "总覆盖率没到 80%" 被卡住。

### 9.1 单元测试（纯函数 + 可 mock 的协调逻辑）

采用 **table-driven test** 风格，每个 case 附一句话注释说明意图。

- **`is_user_window`**：约 20 个用例覆盖 visible / title 空 / `WS_EX_TOOLWINDOW` / `WS_EX_APPWINDOW` / owner / cloaked / blacklist 命中（process 不敏感、class 敏感）/ own_pid 命中 / UWP 真实进程名替换后的 blacklist 行为
- **`Config` 序列化往返**：默认值 identity、缺字段补齐、未知字段忽略、`.corrupt-<ts>` 回退路径
- **Blacklist `globset` 匹配**：精确字符串、`*` 通配、`?` 通配、`{a,b}` 分支、process 大小写不敏感、class 大小写敏感
- **`namechange_throttle`**：首次立即 emit；1s 内第二次记 pending；过 1s 自动 flush；不同 hwnd 独立计数
- **`diff` 算法（sticky Z-order）**：新增 append、消失剔除、已有位置保持、初次填充按输入顺序
- **`move_window_to_monitor` 坐标计算**：窗口小于工作区 / 大于工作区 / 负坐标 / 多 DPI（输入是逻辑坐标，输出仍是逻辑坐标）
- **Worker `supervisor`**：mock 一个会按需崩溃的 worker channel，验证：timeout → retry 一次、二次 timeout → restart、3 次/60s 内 restart → fatal、`emit("worker-restarted")` 时机

### 9.2 集成测试（选择性）

不做 E2E。但下列协调点用真实组件做几个轻量集成测试：

- **Tauri command → worker → reply** 完整往返（用 in-memory worker stub）
- **Config reload** 在 worker 运行中重新加载并影响后续过滤

### 9.3 手动 GUI 验证清单（每次 release 前跑）

清单文件 `docs/superpowers/test-checklist.md` 作为 **Phase 8 交付物**，本规格只规定框架小节：

- 启动与关闭（冷启动 / `--minimized` / `[×]` 拦截 / Tray Exit / Alt+F4 拦截）
- Panel 装饰（暗色主题 / `skipTaskbar` 验证：不在任务栏不在 Alt+Tab / resize 上下限）
- 列表完整性（UWP 实际出现 + 真实进程名 / 工具窗口实际排除 / `OwnWindow` 排除）
- 自动刷新（开窗 / 关窗 / 重命名节流 / 最小化 / 最大化 / 跨虚拟桌面）
- 兜底刷新（锁屏-解锁后 / RDP session 切换后 / 60s 常态轮询触发）
- Activate（普通 / 最小化还原 / 前台锁场景手动制造 / FlashWindowEx 兜底 + UI 脉冲）
- 跨显示器移动（普通 / 最大化窗口 / 最小化窗口 / 主-副屏 DPI 不同）
- 搜索（subsequence / 多 token AND / CJK / 清空恢复 sticky）
- 视图切换（列表 ↔ 网格 / 配置持久 / 显示器分组阈值）
- 配置（`panel_bounds` 自愈：拔副屏后启动 / blacklist 实时生效 / corrupt 备份 + 默认回退）
- Tray（左键 toggle / 右键菜单 / Win11 溢出抽屉指引横幅）
- Worker supervisor（手动 panic 触发自动重启 / 横幅显示 / >3 次/60s fatal modal）
- 长跑（24h CPU < 1% 平均、内存 < 150MB、handle 数稳定）

---

## 10. 自启动 与 Panel/Tray 生命周期

### 10.1 自启动

写注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`：
- 名称：`WindowViewer`
- 值：`"<exe path>" --minimized`

### 10.2 Panel 生命周期

- 启动时若带 `--minimized`：**只装 Tray + 启动 worker**，**不创建 Panel**（省下 WebView2 冷启耗时和内存）。
- 启动时不带 `--minimized`：立即创建并显示 Panel。
- 用户首次从 Tray 触发 Show：创建 Panel，之后**保留**（不销毁），后续 Show/Hide 都是 `show()`/`hide()`，零延迟、保留滚动位置和搜索框状态。
- 关闭语义统一：**Panel 的 `[×]` 按钮、Alt+F4、系统菜单"关闭"** 全部拦截为 `hide()`（Tauri 里 `CloseRequested.prevent_close()`）。真正退出进程**只能通过 Tray → Exit**。

### 10.3 Tray 交互

| 操作 | 行为 |
|------|------|
| 左键单击 Tray 图标 | toggle Show/Hide Panel |
| 右键 Tray 图标 | 弹出菜单：Show / Refresh / Settings / Exit |
| 双击 Tray 图标 | 不特殊处理（= 两次单击 toggle，等价回原状） |

### 10.4 Panel 位置自愈

启动时（以及收到 `monitors-changed` 时）验证 `panel_bounds`：
- 用 `MonitorFromRect(MONITOR_DEFAULTTONULL)` 检查保存的矩形是否在当前任一显示器的工作区内（或与某个工作区有显著重叠，比如 ≥ 50%）。
- 不在 → fallback 到主显示器右下角的默认 400×900 位置。
- **不覆盖 config 文件中的 `panel_bounds`**：用户插回副屏后下次启动还能回到原位置。
- 用户主动拖动/调整 Panel 后才更新 config。

### 10.5 关闭语义带来的副作用与对冲

| 场景 | 对冲 |
|------|------|
| 用户以为 `[×]` 退出了，又重新打开 → 困惑 | 首次 `[×]` 弹一次性提示："已最小化到系统托盘，右键托盘图标可彻底退出"；记 `close_to_tray_hint_shown: true` |
| 开发期 `[×]` 被劫持，调试不便 | `#[cfg(debug_assertions)]` 直接放行 `[×]`，不拦截（仅 Debug 构建） |
| `--minimized` 启动后用户再点 exe → 第二实例 | 接入 `tauri-plugin-single-instance`；第二实例触发回调 → show 已有 Panel，自身退出 |
| Win11 默认把第三方 Tray 图标塞进溢出抽屉 → 找不到入口 | 首次启动时 Panel 顶部显示一次性横幅："建议把 WindowViewer Tray 图标拖到任务栏常驻"；与上面 `[×]` 提示统一为一次性"首次启动引导" |
| Worker 崩溃，Panel 处于 hide 状态时用户看不到 error modal | Worker 崩溃事件先强制 show Panel，再弹 modal |

---

## 11. 分阶段实施路线（Phase 概要）

详细 Implementation Plan 由后续 writing-plans skill 产出，这里给出 Phase 划分。每行末尾标注对应规格章节，方便实施时定位。

| Phase | 内容 | 预估 |
|-------|------|------|
| 0 | 环境：cargo-tauri init / git init / `.editorconfig` / clippy / rustfmt / 最小 GitHub Actions CI（cargo test + clippy + fmt check） | 45 min |
| 1 | MVP：worker 框架（§3.1）+ **Supervisor + retry/restart**（§8.2）+ **tauri-plugin-single-instance**（§10.5）+ `list_windows` + `activate`（§5.4 主路径）+ 列表 UI 渲染 + **sticky Z-order**（§6.3）+ Panel 装饰（§6.5） | 3 h |
| 2 | **图标懒加载**（`GetIcon` 命令 + 复合 key 缓存，§5.5）+ WinEventHook（§4.4 完整事件清单）+ 节流/debounce（§4.4） | 2.5 h |
| 3 | 关闭/最小化/最大化 + **搜索框**（fuzzy + 多 token，§6.4）+ 键盘导航 | 1.5 h |
| 4 | 多显示器枚举 + 跨显示器移动含 Activate 收尾（§5.3）+ 右键菜单 + **Activate 三层 fallback**（FlashWindowEx + UI 列表项脉冲，§5.4） | 2 h |
| 5 | 配置持久化（含 `panel_bounds` 自愈，§10.4）+ 黑名单（globset，§5.1 + §10）+ 自启动（§10.1）+ SettingsWindow UI（§6.6）+ **首次启动引导横幅 + close-to-tray 提示**（§10.5） | 2 h |
| 6 | Tray（§10.3）+ `[×] / Alt+F4` 拦截（§10.2）+ Always-on-Top toggle 绑 config（§6.5） | 1.5 h |
| 7 | 网格视图（MVP：大图标 + 渐变） | 1.5 h |
| 8 | 错误处理收尾 / 日志 / **兜底刷新**（系统事件订阅 + 60s 轮询，§4.5）/ 视觉打磨 / README + **手动测试清单实际填写**（§9.3 框架 → 完整 markdown）+ **表驱动单元测试**（§9.1） | 3 h |
| 9（可选） | DWM Thumbnail 升级网格视图 + UWP AppX manifest 图标解析（§5.5） | 4 h |

**合计 ~17.5 小时**（不含可选 Phase 9）。

**Phase 顺序的关键依赖**：
- Supervisor 必须在 Phase 1 就有，否则 Phase 2 调 hook 一崩溃就要手动 kill 进程。
- 单实例 plugin 必须在 Phase 1，否则开发期反复启动会撞双实例。
- Sticky Z-order 在 Phase 1 渲染时就建立，避免 Phase 3 之后大改。
- 图标懒加载协议在 Phase 2 就定，避免 IPC 形状反复改。

---

## 12. 风险与缓解

| 风险 | 缓解 |
|------|------|
| `SetForegroundWindow` 因前台锁失败 | AttachThreadInput trick；仍失败则 FlashWindowEx + UI 列表项脉冲（不弹 toast、不要求用户做事） |
| UWP cloaked 窗口噪音 | DWMWA_CLOAKED 过滤 + ApplicationFrameHost 真进程识别 |
| 高 DPI 多屏坐标错误 | manifest 声明 PerMonitorV2 DPI awareness |
| WinEventHook 某些环境不触发 | 系统事件订阅（WTS/DISPLAYCHANGE/DEVICECHANGE）+ 60s 常态轮询双保险；F5 强制刷新（详见 §4.5） |
| Antivirus 误报 Tauri 二进制 | 后续考虑代码签名；初期不做 |
| Cargo 首次编译 `windows` crate 慢（5-10 min） | README 文档化说明 |
| DWM Thumbnail 与 WebView 元素对齐复杂 | 单独 Phase 9 处理；MVP 用图标方案 |
| Tray 在某些 Windows 主题下图标显示问题 | Tauri 内建处理，必要时换 ico 格式 |

---

## 13. 不在范围内（YAGNI）

明确**不做**的事，避免范围蔓延：

- 虚拟桌面切换 / 管理
- 窗口分屏 / 平铺管理（FancyZones 那类）
- 全局快捷键唤出面板（面板已经常驻）
- 网络远程窗口管理
- 多用户 / 多会话
- Linux / macOS 支持
- 自动更新机制
- 代码签名
- 国际化（先做中英两份按需切换或简单一份英文 UI）
- 主题切换（暗色硬编码）
- 拖拽窗口排序
- 按标题模糊排除（blacklist 只看进程名/类名；标题匹配等用户实际需求出现再做）

---

## 附录 A：参考资源

- [Raymond Chen — When should a window appear in the taskbar?](https://devblogs.microsoft.com/oldnewthing/20071008-00/?p=24863)
- [Tauri 2 docs](https://v2.tauri.app)
- [windows crate](https://github.com/microsoft/windows-rs)
- [DWM Thumbnail API](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmregisterthumbnail)

