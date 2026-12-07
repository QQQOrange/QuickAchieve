# Quick Achieve v3.0.6

> 这一版只修一个 bug，但它是用户**每次重启电脑都会撞上**的那种：开机自启之后，
> 任务栏上多出一个本程序的窗口 —— 点它没反应，关掉它这个软件就"废了"
> （托盘还在，但划词横条再也不弹）。根因不在本项目的业务代码，而在底层窗口库
> tao 的样式处理；顺手把同一根源引起的第二个隐患（浮层窗口每次显示都闪一个
> 任务栏按钮）也一起修掉。界面与配置格式一字未变，覆盖 exe 即可升级。

**SHA256: 0000000000000000000000000000000000000000000000000000000000000000**

## 一、症状与根因

### 用户看到的

- **只有重启电脑后**才出现：任务栏里多一个属于本程序的窗口；
- 点它没有任何反应（不弹窗、不聚焦、不恢复）；
- 右键「关闭窗口」把它关掉之后，软件本体还活着（托盘图标在），但**划词横条、
  网格页、右键菜单全都不再出现** —— 等于核心功能没了。

### 为什么会有这个窗口

本程序没有主窗口，但有且只有一个"根窗口"：横条窗（`QuickAchieveBar`）。
它**一直是 `WS_VISIBLE`** —— 所谓"收起"不是隐藏，而是把它挪到屏幕外
（`bar_geo.rs` 里有说明：`ShowWindow(SW_HIDE)` 会让 WebView2 停在隐藏态不再复绘，
所以只能挪位置）。也就是说：它始终是一个"显示中的顶层窗口"，
**任务栏要不要给它一个按钮，完全取决于它的扩展样式**。

而这个样式是错的。`tao-0.37.2/src/platform_impl/windows/window.rs` 建窗口时：

```rust
Parent::None => { window_flags.set(WindowFlags::ON_TASKBAR, true); None }
```

—— **任何没有 owner 的顶层窗口都会被打上 `WS_EX_APPWINDOW`**（"我应该在任务栏"），
那个分支**根本不看** `skip_taskbar`。`with_skip_taskbar(true)` 的实现是在建完
窗口之后调一次 `ITaskbarList::DeleteTab(hwnd)`，删的是**此刻已经存在**的按钮，
窗口样式一个字都没改。

于是两种启动方式的结果完全不同：

| 启动方式 | 发生了什么 | 用户看到 |
| --- | --- | --- |
| 双击启动 | explorer 早就在了 → 按钮建出来 → `DeleteTab` 当场删掉 | 正常 |
| **开机自启** | 我们的窗口比 explorer 的任务栏还**早** → 那次 `DeleteTab` 删的是空气 → 任务栏起来后枚举一遍可见顶层窗口，按钮补上 | 一个关不掉的幽灵窗口 |

删不掉也是同一个原因：样式里还写着 `WS_EX_APPWINDOW`，之后无论 explorer 重启
多少次、枚举多少次，都会认为"它该在任务栏"。

实测证据（同一台机器，开机自启起来的实例）：

```
hwnd=0x10342 visible=True title='QuickAchieveBar'
  style=0x14C80000  ex=0x8040198
  TOOLWINDOW | APPWINDOW | NOACTIVATE | VISIBLE   rect=(-10000,-10000,...)
```

`TOOLWINDOW` 与 `APPWINDOW` 同时存在（前者说"别进任务栏"、后者说"进"），
而 shell 认的是后者。

### 为什么"点它没用、关它要命"

- 点不动：窗口带 `WS_EX_NOACTIVATE`，又在屏幕外，任务栏把它"激活"也没有可看的东西；
- 关掉就废：`CloseRequested` 没被拦（只有 lock / settings 两页拦了），
  窗口一销毁，`WINS` 里那个槽位连同 `WebView2` 一起被拆 —— 横条、网格页、
  右键菜单全挂在这一个窗口上，之后永远不会再出现。

## 二、改了什么

### 1. 样式自己钉一遍（根因修复）

`win.rs` 新增 `force_tool_window(hwnd)`：清掉 `WS_EX_APPWINDOW`、补上
`WS_EX_TOOLWINDOW`，返回"样式是否真的变了"。
`make_overlay` / `make_click_through` 都改成先过它。

`t.rs` 在两个点上调用：

- **建窗后立刻一次**（还没建 WebView2，也就还没有任何用户可见的画面）——
  开机自启下这一步发生在 explorer 起来之前，于是任务栏后来怎么枚举都不会
  再给它建按钮；
- **`show()` 之后再一次** —— tao 的 `set_visible` 会
  `SetWindowLongW(GWL_EXSTYLE, new.to_window_styles())` **整体重写**扩展样式，
  而 `ON_TASKBAR` 是建窗时定死的，于是**每显示一次** `WS_EX_APPWINDOW` 就回来、
  `WS_EX_TOOLWINDOW` 被抹掉。这个隐患影响所有 `skip_taskbar` 的浮层
  （提示条 / 框选遮罩 / 翻译 / 识别结果…）：以前每次显示都会在任务栏闪一个按钮，
  还能被 Alt+Tab 抓到。现在显示完补钉一遍，`WinSlot` 里记住这个事实。

已经建出来的按钮不归样式管，所以样式真变了时再调一次
`win::taskbar_delete_tab(hwnd)`（`ITaskbarList::DeleteTab`）。
⚠ 它必须在**临时线程**上先 `CoInitializeEx(MTA)` —— 主线程的公寓是 tao 的
`OleInitialize` 定的 STA，在主线程改成 MTA 会让后面建 WebView2 窗口直接失败
（`RPC_E_CHANGED_MODE`，`lnk_target` 那段注释里踩过同样的坑）。

### 2. 横条窗不许关

横条窗的 `CloseRequested` 现在会被 `prevent_close()` 拦下并记一条日志。
正常路径本来关不到它（无边框 + `WS_EX_NOACTIVATE`，Alt+F4 打不着），但那个
幽灵按钮右键「关闭窗口」可以 —— 拦下之后，误关不会再把软件废掉。
真退出仍走托盘「退出」→ `quit_with_sync` → `app().exit()`，不经过这条路径。

⚠ 拦截挂在**窗口自己**的 `on_window_event` 上，**不是** main.rs 末尾那个
`Builder::on_window_event`：后者的回调在 `t.rs` 里被塞进 `BUILDER_WIN_EVENT`
之后**再也没有任何读取点**（全仓 grep 只有「定义」和「赋值」两处），
即整条全局回调一直是**死代码**。这一点是本次排查的副产品：同一段死代码里
写的 `lock` / `settings` "关不掉"逻辑其实也从未生效。本次**不动**窗管主链路
（那会把风险放大到一个只想修任务栏的版本里），只把横条这条挂到真正会执行的
路径上，死代码的事单独记为待办。

## 三、验证

真机上三种状态的扩展样式对比（`GetWindowLongPtr(GWL_EXSTYLE)` 直接量）：

| 进程 | 扩展样式 | 任务栏含义 |
| --- | --- | --- |
| 旧版，开机自启（用户实际在跑的那个） | `0x8040198` = `TOOLWINDOW｜APPWINDOW｜NOACTIVATE｜…` | **会建按钮** |
| 旧版，隔离实例（同机对照） | `0x40118` = `APPWINDOW｜…` | **会建按钮** |
| 新版，隔离实例 | `0x198` = `TOOLWINDOW｜…`（无 `APPWINDOW`） | 不会建按钮 |

explorer 的规则是"有 `APPWINDOW`，或者既不是 `TOOLWINDOW` 又没有 owner，
才建按钮"。这条位清掉之后，**无论任务栏早于还是晚于本程序启动**都不会再建；
旧版之所以只在重启后出问题，正是因为开机时那次 `DeleteTab` 删在了任务栏
建起来之前。

另外三条：

- `工具窗样式只清任务栏位` 单测：清 `APPWINDOW`、补 `TOOLWINDOW`、**其余位
  一位不动**（`TOPMOST`/`NOACTIVATE` 被顺手洗掉的话横条就不置顶/会抢焦点，
  比原 bug 更难查），且幂等。
- `cargo test --release`：**581 passed / 0 failed / 2 ignored**（含上面这条新用例）。
- `node tools/check-all.js` 五项自检（UI / 页面 / 命令表 / 英文覆盖 / 设置项）
  全绿（在发布流程里跑）。

### 关窗拦截验证到什么程度（说清楚，不含糊）

样式那部分是**实测**的（两种启动状态各量一次 `GWL_EXSTYLE`，见上表）。
关窗拦截这一条**没法在本机端到端跑出来**，原因与改动无关：隔离实例的
WebView2 初始化会停在 `bar: 开始建第一个 WebView2 窗口` 这一行——
旧版 exe 的隔离实例表现完全一样（同一个既有问题），于是 `setup` 走不到
注册 handler 那一步。此前"发 `WM_CLOSE` 后窗口还在、进程还在"只能证明
**tao 没有销毁窗口**，不能证明拦下的是我们的代码，所以不拿它当证据。

这条改动是**逐层读源码**核对的：

1. `tao-0.37.2` 的 `WM_CLOSE` 分支只发事件、**自己绝不销毁窗口**
   （`result = ProcResult::Value(LRESULT(0))`，`event_loop.rs:999`）——
   窗口的死活完全由下一层决定，没有"tao 抢先销毁"的可能；
2. t.rs 的 `handle_window_event` 按 label 取出 handlers 逐个调用
   （`t.rs:2355-2372`），`CloseRequested` 走完再看 `CloseApi::prevented`
   这个 `Arc<Mutex<bool>>`；`WebviewWindow::on_window_event` 写的正是
   同一张表（`t.rs:840`）；
3. **没 prevent 才** `WINS.remove(label)` → `slot.window.take()`，即 drop 掉
   tao 的 `Window` → `DestroyWindow` —— 这正是用户报的"关掉就废了"；
   prevent 了就不进这一支。

也就是说：这条补丁是"样式修复之后仍然双保险"的性质，核心修复（任务栏不再建
按钮）本身有实测支撑。


## 四、已知取舍

- 横条窗仍然常驻 `WS_VISIBLE`（挪到屏幕外）。改成真正隐藏会让 WebView2
  停止复绘，那是更严重的回归，故不动。
- `force_tool_window` 只能管到本程序自己的窗口。若第三方工具（任务栏美化、
  窗口管理器）主动把窗口"钉"到任务栏，那不在本修复范围内。
