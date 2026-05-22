# Tauri 2 + Rust 作为技术栈

WindowViewer 是常驻 Windows 桌面工具，需要：(a) 紧凑内存占用（常驻整天），(b) 直接调 Win32 / COM 完成窗口枚举、图标提取、跨显示器移动，(c) 灵活的 UI 用于列表/网格/搜索/设置。

选 **Tauri 2 + Rust 后端 + 原生 HTML/CSS/JS 前端**。理由：

- **Rust + `windows` crate** 是当下调 Win32 最舒服的非 C/C++ 方案：类型安全、内存安全、零运行时开销、与 COM 互操作良好。
- **Tauri 2** 提供轻量 WebView2 容器（不带 Chromium，内存占用比 Electron 少一个量级），命令/事件模型恰好对应我们 UI ↔ worker 的 IPC 需要；它内建系统托盘、自动更新、单实例锁、autostart 等周边设施。
- **WebView2** 已经是 Windows 10/11 标配，没有额外分发负担。

考虑过被否的：
- **Electron**：内存占用对常驻工具来说不可接受；调 Win32 还得过 Node N-API 一层 FFI。
- **WPF / WinUI 3 + C#**：UI 框架强，但作者更想在 Rust 里建立 Windows 桌面工具栈；C# 调 COM/Win32 也舒服但工程组织偏重。
- **纯 C++/Win32 + 嵌入 WebView2**：写起来痛，长期维护成本高。

锁定影响：换走 Tauri/Rust 等于重写。可接受。
