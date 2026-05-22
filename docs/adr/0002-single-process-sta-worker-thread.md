# 单进程 + 专属 Win32 STA Worker 线程

WindowViewer 需要从一个 Tokio 异步运行时驱动的 Tauri 应用里频繁调 Win32（`EnumWindows`、`SetForegroundWindow`、COM 图标提取、`SetWinEventHook`）。这些调用有线程亲和性、需要 STA COM 初始化、需要 Win32 消息泵——直接放进 Tokio 任务里会非常脆弱。

选 **单进程 + 一个专属 STA worker 线程**，所有 Win32/COM 调用都在这个线程上串行执行。

- Tauri 主线程：纯 UI 和 IPC，不直接调任何 Win32 API。
- Worker 线程：启动时 `CoInitializeEx(STA)`，注册所有 `SetWinEventHook`，跑原生 `GetMessage` 消息泵。
- UI → Worker 用 `tokio::sync::mpsc::Sender<WorkerCmd>`，命令带 `oneshot::Sender<Result>` 用于回值。
- Worker → UI 通过 `tauri::AppHandle::emit()` 推事件。
- 命令传进 Worker 通过 `PostThreadMessage(WM_USER_CMD, ..)` 把 `Box<WorkerCmd>` 塞进 lparam，由消息泵分发。
- 单线程独占共享状态（`icon_cache`、`namechange_throttle` 等），不需要锁。

考虑过被否的：
- **Tokio `LocalSet` + Win32**：Tokio 不能跑 Win32 消息泵（`GetMessage` 阻塞会饿死 reactor），且 hook 回调线程亲和性强。
- **多 worker 线程**：状态需要锁，COM 跨线程语义复杂，没有性能收益（瓶颈是 Win32 调用本身的串行性）。
- **独立 worker 进程**：增加 IPC 复杂度（管道、协议），增加打包/部署/崩溃恢复负担，对一个本地工具是过度设计。

锁定影响：换并发模型等于重写 `worker/` 整个模块，但 `win32/` 子模块（纯函数 Win32 包装）可以原样保留。
