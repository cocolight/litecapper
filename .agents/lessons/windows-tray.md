# Windows 托盘注册、排障与验收

本页记录托盘消失反复出现后的有效做法。遇到托盘图标不见、右键菜单缺失、`os error 5` 或 `Error removing system tray icon`，先按本页查，不要先改菜单或业务代码。

## 先判完整性，再判源码

Windows 只允许普通用户完整性（Medium）及以上的进程向资源管理器注册通知图标。**Low Mandatory Level 的构建产物调用 `Shell_NotifyIconW(NIM_ADD)` 会被拒绝访问，返回系统错误 5。** 这是产物或构建环境的权限标签问题，不是图标数据、快捷键或菜单代码错误；应用无法从低完整性进程内部自行提权。

先查目录和最终可执行文件：

```powershell
icacls target | Select-String Mandatory
icacls target\debug\litecapper.exe | Select-String Mandatory
```

期望标签是 `Medium Mandatory Level` 或更高。出现 `Low Mandatory Level` 时，错误链通常是：

1. 低完整性进程注册 `NIM_ADD` 被拒绝（错误 5），窗口上显示「注册系统托盘图标失败」。
2. 应用若把这次失败当作致命错误并释放尚未注册的托盘对象，旧封装删除图标也失败，再打印 `Error removing system tray icon`。

两行报错是同一根因的两次表现。后台重试可以避免误报和等待外壳恢复，但不能代替 Medium 完整性。

## 修复方法

由拥有修改标签权限的普通用户或管理员进程，把构建目录及已有子文件提升为 Medium：

```powershell
icacls target /setintegritylevel "(OI)(CI)M" /T /C
```

然后核对目录、最终可执行文件都已是 Medium。普通用户完整性重新构建，再次确认新生成的产物仍为 Medium。新文件只继承父目录的标签：只改一个旧 exe 不够；删除 target 后在低完整性父目录下重建仍会重新继承 Low，需要重新检查并修复新目录。

低完整性进程通常不能给 Medium 目录写盘，也不能自行改标签。应换用普通用户完整性的终端构建，不要把“写 target 失败”误判成 Rust 或依赖故障。标签属于本机构建环境，不写入仓库。

## 当前实现与不变量

托盘由 [tray.rs](../../src/platform/tray.rs) 直接使用 Win32，不再依赖会吞掉 `NIM_ADD` 结果的封装。后续修改保持这些不变量：

- 托盘是隐藏顶层窗口，图标由现有 RGBA 图案经 GDI 创建；不要让它出现在任务栏或抢占焦点。
- 只有图标或窗口创建失败才算初始化失败。`NIM_ADD` 失败时保留对象，每秒重试；收到 `TaskbarCreated` 立即重新注册；成功后停止重试并更新悬停提示。
- 只在曾注册成功时调用 `NIM_DELETE`，析构不向 stderr 输出错误。
- 右键菜单使用原生弹出菜单，顺序固定为「显示主界面」「设置」「关于」「退出」，退出前有分隔线；左键单击显示主界面。菜单定义在 [platform/mod.rs](../../src/platform/mod.rs) 的 `TRAY_MENU`，动作由同一处的 `event_from_menu_id` 映射到 `PlatformEvent`。
- 设置、关于窗口的刷新、显示、置前逻辑在主窗口菜单与托盘菜单间共用，不复制第二套状态。修改入口见 [main.rs](../../src/main.rs) 的 `show_settings_window`、`show_about_window` 与平台事件回调。
- 架构取舍与原因见 [ADR-0011](../adr/0011-native-windows-tray.md)。旧封装和 Low 完整性标签是两种不同的坑，不要用一个去掩盖另一个。

## 标准验收顺序

1. 确认最终 exe 是 Medium 或更高；以普通用户完整性、从资源管理器或正常终端启动，不用低完整性自动化进程代替。
2. 主窗口状态应为「就绪」或正常业务提示，不出现托盘注册失败；程序标准错误为空。Windows 通知图标设置里可看到该 exe 的记录，但最终以任务栏实际可见和可操作为准。
3. Windows 11 默认把新图标放在隐藏图标溢出面板，点任务栏 `^` 找到深色圆底红点图标。看不到时先确认是否只是被收起，不要直接判定注册失败。
4. 右键图标，逐项确认顺序与效果：显示主界面恢复并置前；设置打开并置前且字段是当前值；关于打开并置前；退出结束进程。再验证关闭主窗口只隐藏、左键单击能恢复、设置/关于关闭只隐藏各自窗口。
5. `Shell_NotifyIconGetRect` 在图标被收起时可能返回失败，外部低完整性进程调用 `NIM_MODIFY` 也可能被拒绝访问；这些都不能单独证明图标未注册。真实右键点击与四项动作必须人工确认，自动化测试不能代替。

## 自动化覆盖与修改清单

- [platform.rs 测试](../../tests/platform.rs) 锁定菜单顺序、标签文字和四项事件映射。
- [tray.rs 测试](../../src/platform/tray.rs) 在 Windows 上创建真实 GDI 图标与隐藏窗口，防止资源创建回归。
- 项目全量检查：`cargo test`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 和构建。
- 增减菜单项时同回合改 `TRAY_MENU`、事件映射、主窗口处理、测试、使用者说明和 ADR 关系；不要只在 `TrackPopupMenuEx` 的调用处硬编码。
- 涉及 Windows 桌面能力的完成判定遵循 [definition-of-done.md](../definition-of-done.md)；本页对应的完整验收见 [ROADMAP.md](../../ROADMAP.md) 的托盘修复条目。
