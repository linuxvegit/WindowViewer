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

| # | 决策点 | 选择 |
|---|--------|------|
| 1 | 技术栈 | Tauri 2 + Rust (后端) + 原生 HTML/CSS/JS (前端) |
| 2 | 窗口范围 | 任务栏窗口 + 同应用多窗口 + UWP 支持 |
| 3 | 面板形态 | 普通窗口 + 可选 Always-on-Top（默认关闭） |
| 4 | 激活行为 | 仅置顶目标窗口，鼠标光标不动 |
| 5 | 自动刷新 | 全部 hook 事件监听 + 单窗口 NAMECHANGE 节流 |
| 6 | 配置位置 | `%LOCALAPPDATA%\WindowViewer\config.json` |
| 7 | 关闭按钮 | [×] 最小化到系统托盘，托盘菜单提供 Show/Refresh/Settings/Exit |
| 8 | 测试策略 | 纯 Rust 单元测试（过滤/节流/配置/坐标）+ 手动 GUI 验证清单 |
| 9 | 进程/线程模型 | 单进程 + 专用 STA Win32 worker thread |
| 10 | 视图模式 | 列表视图 + 网格视图，用户切换，配置持久化 |
| 11 | 网格缩略图 | MVP 用大图标+渐变背景；后续 Phase 升级到 DWM Thumbnail |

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
   │   │   ├─ SetWinEventHook(创建/销毁/改名/前台/显示/隐藏)│       │
   │   │   ├─ 自定义消息队列 (PostThreadMessage)            │       │
   │   │   └─ GetMessage 循环:                              │       │
   │   │       ├─ WM_HOOK_EVENT → 节流+debounce → emit     │       │
   │   │       └─ WM_USER_CMD   → 执行 → oneshot 返回      │       │
   │   │   State (无锁单线程独占):                         │       │
   │   │     - icon_cache, namechange_throttle, self_hwnd  │       │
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
│   ├── index.html              # 主面板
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
        │   └── filters.rs      # is_taskbar_window（核心，重点测试）
        ├── ipc/                # Tauri command 层（薄代理）
        │   └── commands.rs     # #[tauri::command] 集中处
        ├── config/
        │   ├── schema.rs       # Config struct + serde
        │   └── store.rs        # 读写 JSON
        ├── autostart.rs        # 注册表 Run 键
        ├── tray.rs             # 系统托盘
        ├── window_persist.rs   # 主窗口 move/resize → config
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
    pub icon_data_url: Option<String>,  // "data:image/png;base64,..."；None=用前端缓存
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

**为什么用全量而非增量**：UI 直接 replace state，无合并逻辑；50 窗口 × ~200 字节 + 图标按需带 (None 时用前端缓存)，节流后 < 10Hz，传输上限 ~50KB/s，可接受。

### 4.4 节流和 debounce

```
收到 hook 事件:
  CREATE/DESTROY/SHOW/HIDE/FOREGROUND:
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

---

## 5. 关键算法

### 5.1 `is_taskbar_window` 判定（核心过滤）

参考 Raymond Chen 官方规则：

```rust
pub fn is_taskbar_window(attrs: &WindowAttrs, blacklist: &Blacklist) -> bool {
    if !attrs.is_visible { return false; }
    if attrs.title.is_empty() { return false; }
    if attrs.is_cloaked { return false; }
    if blacklist.matches(&attrs.process_name, &attrs.class_name) { return false; }

    if (attrs.ex_style & WS_EX_APPWINDOW) != 0 { return true; }
    if (attrs.ex_style & WS_EX_TOOLWINDOW) != 0 { return false; }
    if attrs.owner_hwnd != 0 { return false; }
    true
}
```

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
```

**DPI 提示**：manifest 声明 PerMonitorV2，避免不同 DPI 屏间坐标偏差。

### 5.4 可靠激活窗口

```rust
if is_iconic(hwnd) { ShowWindow(hwnd, SW_RESTORE); }
if SetForegroundWindow(hwnd) { return Ok(()); }  // fast path

// 前台锁场景：AttachThreadInput trick
let cur = GetCurrentThreadId();
let tgt = GetWindowThreadProcessId(hwnd);
if cur != tgt {
    AttachThreadInput(cur, tgt, TRUE);
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    AttachThreadInput(cur, tgt, FALSE);
}

// 兜底校验
if GetForegroundWindow() == hwnd { Ok(()) } else { Err(ActivationFailed) }
```

### 5.5 图标提取回退链

```
UWP: AppX manifest → PNG
非 UWP:
  1. WM_GETICON ICON_BIG → ICON_SMALL2 → ICON_SMALL
  2. GetClassLongPtr(GCL_HICON)
  3. ExtractIconEx(exe_path, 0)
全失败: 返回 None（UI 用默认占位）
```

**缓存**：双键 `(hwnd) → Arc<Vec<u8>>` 主缓存；`(exe_path) → Arc<Vec<u8>>` 二级回退（窗口关闭重开 hwnd 变了但 exe 同）。LRU 上限 500 项。

---

## 6. UI 设计

### 6.1 主面板布局（暗色主题，约 360–480 px 宽）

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
| F5 | 强制刷新 |
| 视图切换 [☰▦] | 切换列表/网格，记忆到配置 |
| 显示器分组 | 多于 `group_threshold`（默认 10）个窗口且多显示器时启用 |

### 6.3 设置面板（独立 settings.html）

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
    "class_names": ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"]
  },
  "panel_bounds": null,
  "view_mode": "list",
  "always_on_top": false,
  "auto_start": false,
  "refresh_debounce_ms": 100,
  "namechange_throttle_ms": 1000,
  "group_by_monitor": true,
  "group_threshold": 10
}
```

**容错**：未知字段忽略；缺字段用默认值补齐；解析失败 → 备份原文件为 `.corrupt-<ts>` → 用默认值启动 → 托盘弹气泡通知。

**首次启动默认值**：`panel_bounds = null` → 程序检测到 null 后取主显示器工作区右下角放置一个 400×900 面板，并在用户首次拖动 / 调整大小后持久化具体坐标。这样不会出现把面板默认放到不存在的显示器上的情况。

**UWP 与 blacklist 关系（重要）**：默认 blacklist **不包含 `ApplicationFrameHost.exe`**——因为 `is_taskbar_window` 过滤之前会对 UWP 窗口先做"真实进程识别"（见 §5.2），把 `process_name` 替换成真正的 UWP 应用名（如 `Calculator.exe`）。如果把 host 加入 blacklist，会在替换后仍然以 host 名匹配，导致所有 UWP 应用被错杀。如果用户希望某类 UWP 应用不显示，应该在 blacklist 里写真实的 UWP 进程名。

---

## 8. 错误处理

```rust
pub enum AppError {
    WindowGone { hwnd },          // UI 移除该项触发刷新
    ActivationFailed,             // UI toast "请按 Alt+Tab"
    CloseFailed,                  // UI toast
    MonitorGone { id },           // UI 触发 monitors-changed 刷新
    IconExtractFailed(String),    // 静默回退默认图标
    WorkerChannelClosed(String),  // UI modal "Worker 崩溃，请重启"
    WorkerTimeout,                // 同上
    ConfigCorrupt(String),        // 启动时处理，托盘气泡
    ConfigWriteFailed(io::Error),
    Win32Error(u32, String),
}
```

跨 IPC 边界统一 `From<AppError> for String`。

**日志**：`tracing` + 滚动文件写到 `%LOCALAPPDATA%\WindowViewer\logs\windowviewer.log`，保留 7 天。Debug build 同时 stderr。

---

## 9. 测试策略

### 9.1 单元测试（纯函数）

- **`is_taskbar_window`**：至少 12 个用例覆盖 visible/title/toolwindow/appwindow/owner/cloaked/blacklist 组合矩阵
- **`Config` 序列化往返**：默认值 identity、缺字段补齐、多余字段忽略、glob 匹配
- **`namechange_throttle`**：首次立即 emit；1s 内第二次记 pending；过 1s 自动 flush；不同 hwnd 独立
- **`move_window_to_monitor` 坐标计算**：纯函数版本，覆盖窗口小/大/负坐标场景

### 9.2 手动 GUI 验证清单（每次 release 前跑）

存储位置：`docs/superpowers/test-checklist.md`

详细清单见设计节 6.2，覆盖：启动 / 列表完整性（含 UWP 和工具窗口排除）/ 点击激活 / 自动刷新 / 视图切换 / 搜索 / 键盘 / 操作 / 跨显示器移动 / 配置持久化 / 托盘 / 自启动 / Always-on-Top / 多屏 DPI / 持续 24 小时运行（内存/CPU/句柄稳定性）。

---

## 10. 自启动机制

写注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`：
- 名称：`WindowViewer`
- 值：`"<exe path>" --minimized`

启动时检测 argv 含 `--minimized` → 不显示主窗口，只挂托盘图标。

---

## 11. 分阶段实施路线（Phase 概要）

详细 Implementation Plan 由后续 writing-plans skill 产出，这里给出 Phase 划分：

| Phase | 内容 | 预估 |
|-------|------|------|
| 0 | 环境（cargo-tauri 安装、cargo tauri init、git init） | 15 min |
| 1 | MVP：worker 框架 + list_windows + activate + 列表 UI 渲染 | 2 h |
| 2 | 图标提取 + WinEventHook 自动刷新 + 节流 | 2 h |
| 3 | 关闭/最小化/最大化 + 搜索框 + 键盘导航 | 1 h |
| 4 | 多显示器枚举与跨显示器移动 + 右键菜单 | 1.5 h |
| 5 | 配置持久化 + 黑名单 + 自启动 + 设置面板 UI | 1.5 h |
| 6 | 托盘集成 + [×] 隐藏 + Always-on-Top toggle | 1 h |
| 7 | 网格视图（MVP：大图标+渐变） | 1.5 h |
| 8 | 错误处理 / 日志 / 视觉打磨 / README + 测试清单 | 1.5 h |
| 9 (可选) | DWM Thumbnail 升级网格视图 | 3 h |

**合计 ~12-15 小时**（不含可选 Phase 9）。

---

## 12. 风险与缓解

| 风险 | 缓解 |
|------|------|
| `SetForegroundWindow` 因前台锁失败 | AttachThreadInput trick；仍失败 toast 提示 |
| UWP cloaked 窗口噪音 | DWMWA_CLOAKED 过滤 + ApplicationFrameHost 真进程识别 |
| 高 DPI 多屏坐标错误 | manifest 声明 PerMonitorV2 DPI awareness |
| WinEventHook 某些环境不触发 | 兜底加 30s 轮询；F5 强制刷新 |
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

---

## 附录 A：参考资源

- [Raymond Chen — When should a window appear in the taskbar?](https://devblogs.microsoft.com/oldnewthing/20071008-00/?p=24863)
- [Tauri 2 docs](https://v2.tauri.app)
- [windows crate](https://github.com/microsoft/windows-rs)
- [DWM Thumbnail API](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmregisterthumbnail)

