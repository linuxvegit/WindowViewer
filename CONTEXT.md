# WindowViewer

副屏常驻的窗口切换面板:实时显示桌面上的窗口列表,点击切换/移动/关闭,不依赖快捷键唤出。

## Language

**UserWindow / 用户窗口**:
桌面上一个用户可能想切换到的顶层窗口。判定规则参考 Raymond Chen 的 alt-tab 规则,但加上 cloak 过滤与本地黑名单。**不等于** Windows 任务栏实际显示的窗口集合。每个通过过滤的 HWND 算一个 `UserWindow`,不做同进程/同应用的聚合 —— 同一个 app 开三个窗口就是三个 `UserWindow`,主窗口 + 设置子窗口算两个。
_Avoid_: TaskbarWindow, 任务栏窗口(误导:暗示与 Windows 任务栏一致)

**WindowInfo**:
一个 `UserWindow` 在某一时刻的快照,跨 IPC 边界传给 UI。

**Activate / 激活**:
让一个 `UserWindow` 立即可用,包含三件事:从最小化还原 + Z-order 置顶 + 获得键盘焦点。鼠标光标不移动。是单击列表项的默认行为,也是跨显示器移动后的默认收尾动作。
_Avoid_: Focus(只描述键盘焦点,语义太窄), Show(歧义), BringToFront(只描述 Z-order)

**Panel / 面板**:
WindowViewer 的主列表常驻窗口,唯一,通常停在副屏上。`panel_bounds` 配置项指这一个。
_Avoid_: 主窗口(歧义,WindowViewer 进程里其实没有"主"的概念)

**SettingsWindow / 设置窗口**:
独立的设置子窗口,只在用户打开时存在,关闭即销毁。区别于 `Panel`。
_Avoid_: 设置面板("面板" 已专指 `Panel`)

**Tray / 托盘图标**:
系统托盘里 WindowViewer 的图标,与进程同生命周期常驻。

**OwnWindow / 本进程窗口**:
WindowViewer 进程自己创建的任何顶层窗口(`Panel`、`SettingsWindow`,以及未来的子窗口)。`is_user_window` 过滤时按 PID 排除这一类,不让它们出现在列表里。

## Flagged ambiguities

(暂无)
