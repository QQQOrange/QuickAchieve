# Quick Achieve v3.0.7

> 这一版修的是「选中文字、点横条上的搜索引擎，有时候要等一阵浏览器才出来」。
> 根因不是浏览器慢、也不是网络慢，而是**我们自己把两个会阻塞的动作压在了
> 主线程上**：一个是名字骗人的 `open::that_detached`（在 Windows 上就是同步
> `ShellExecuteExW`），一个是收条时的剪贴板还原（最坏近一秒）。现在前者交给
> 后台线程、后者也交给后台线程，并且两件事与「横条收起」并行。界面与配置格式
> 一字未变，覆盖 exe 即可升级。

**SHA256: 370ED9C4690C72C03F4579B393E50362EE9F3A028DA658F1189335056B970950**

## 一、症状与根因

### 用户看到的

- 划词 → 点引擎 → **有时**立刻弹浏览器，**有时**要等一阵（体感从"顿一下"到几秒）；
- 等待期间整个软件像僵住：横条不再响应、再点别的也没动静；
- 换台机器/换个时间又好了 —— 这种"有时候"最难查。

### 根因 A：`that_detached` 在 Windows 上**根本不 detached**

上一版 `open_search` 里是这么写的：

```rust
let _ = open::that_detached(url);
```

旁边还有一句注释说"that_detached 把 ShellExecuteW 放到后台线程，这里立刻返回"。
**那句话是错的**。`open 5` 在 Windows 上默认开 `shellexecute-on-windows`，
这条 feature 下的实现是（`open-5.x/src/windows.rs:293`）：

```rust
pub fn that_detached<T: AsRef<OsStr>>(path: T) -> std::io::Result<()> {
    ...
    unsafe { ShellExecuteExW(&mut info) }   // 就这一句，没有线程
}
```

而 `open_search` 是**同步命令**：`qa-macros` 只看函数有没有 `async` 关键字
（`is_async = f.sig.asyncness.is_some()`），`t.rs` 的 `run_ipc` 对同步命令
**直接在主线程上调用**（见那段 `if is_async` 的注释：异步命令才丢工作线程）。

于是「点一下引擎」= 在主线程上同步等 shell 找关联程序 + 和浏览器做 DDE 握手。
浏览器冷启动时 DDE 要等到浏览器把 URL 吃下去才结束，这期间主线程被占死：
WebView2 的 IPC、横条的重绘、用户的下一次点击全在排队。

### 根因 B：收条时同步还原剪贴板（最坏近一秒）

`dismiss_bar()` 第一句就是 `clip::restore_deferred()` —— 微信那种"替用户按
Ctrl+C"的场景，要在横条收起时把剪贴板还回去。它的重试预算是：

```rust
for attempt in 0..6 {
    if let Some(now) = read_text_any_within(2) { ... return; }   // 2 × 10ms
    std::thread::sleep(Duration::from_millis(80));               // 6 × 80ms
}
```

6 × (20ms + 80ms) ≈ **600ms**，`restore()` 自己还有最多 30 × 10ms 的
`OpenClipboard` 重试。而 `dismiss_bar()` 正是 `open_search` 调的，且跑在主线程上。

所以"点引擎"这条命令的主线程开销 = 剪贴板还原（最多约 900ms）+ ShellExecuteEx
（十几毫秒到秒级），浏览器启动排在最后。**"有时候"取决于剪贴板那一刻有没有被
别的程序（微信/浏览器）占着。**

### 顺带实测：直起浏览器并不会更快，所以没做

「绕开 shell，直接 CreateProcess 起默认浏览器」是这类问题的常见偏方。本机
（Edge 已在运行）实测：

| 方式 | 第 1 次 | 第 2 次 |
| --- | --- | --- |
| `ShellExecuteExW`（原路径） | 12.3ms | 96.2ms |
| `CreateProcessW` 直起 msedge + `--single-argument` | 22.7ms | 22.7ms |

直起**没有优势**（热态常常更慢），却要读 `UserChoice` → `HKCR\...\command`、
解析引号与 `%1`、兜住 UWP/AppX 关联 —— 多一份解析就多一处会碎的地方。
真正浪费的是**主线程被占住**，不是 ShellExecute 慢那几十毫秒。所以只做
"搬到后台"，不引入快速通道。

## 二、改了什么

1. **`main.rs::open_search`**：把「打开浏览器 + AI 引擎顺手写剪贴板」整段 move
   进 `std::thread::spawn`，并且**放在 `dismiss_bar()` 之前** —— 浏览器启动与
   收条并行。主线程只剩改状态、挪窗口这点活。
2. **`bar_lifecycle::dismiss_bar`**：剪贴板还原改成 `spawn`。先用新加的
   `clip::deferred_pending()` 看一眼，没有待还原的东西就不开线程（收起是高频动作）。
   ⚠ 位置仍在 `dismiss_held()` 判断**之前**，语义不变：即使这次收起被挂起，
   最终也一定会还原。
3. **`main.rs::open_link`**：横条上那颗 🔗 是同一个根因（同一个 `that_detached`），
   一起挪到后台线程，放在 `dismiss_bar()` 之前。
4. **`shutdown_common`**：退出前**同步**调一次 `clip::restore_deferred()`。
   后台化之后，退出瞬间那个线程可能还没被调度，进程就没了 —— 用户口径是
   「横条消失后恢复剪贴板」，这条兜底不能省。没有待还原的东西时它是空转。
5. **`clip_open.rs`**：把"`that_detached` 发起后立刻返回"的错误注释更正，并写明
   这条**故意保持同步**：它的返回值要告诉前端"到底打开没有"，不能为了快而谎报。

## 三、验证

- `cargo test --release`：**581 passed / 0 failed / 2 ignored**。
- `node tools/check-all.js`：五项自检（UI 874 / 页面 56 / 命令表 / 英文覆盖 /
  设置项）全绿 —— 在发布流程里跑。
- 新增两行计时埋点，下次再觉得慢可以直接看数：
  - `⏱ open_search: <引擎> 进命令 → 浏览器已发起 + 横条收起 = Nms`
  - `⏱ open_search: <引擎> 后台 ShellExecuteEx 返回 = Nms`

### 为什么这次也没有"点一下试试"的端到端截图

本机会话里 Quick Achieve 的 WebView2 初始化会停在
`bar: 开始建第一个 WebView2 窗口`（旧版 exe 同样，与本次改动无关），
隔离实例根本弹不出横条，点不到引擎。所以验证靠的是：命令调度链路的源码
（`is_async` 的判定 + `run_ipc` 直接在主线程调用）+ 上面的实测数据 + 全套测试。

## 四、已知取舍

- 延迟还原异步化后，极端时序（点引擎后几乎立刻退出进程）可能少还原一次剪贴板；
  正常退出有 `shutdown_common` 的同步兜底。
- 浏览器自身的冷启动时间不受我们控制。这次改的是"我们不再挡在它前面"，
  不是"让它更快启动"。
