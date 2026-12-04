# Quick Achieve v3.0.5

> 这一版修的是**权限提升链**和**界面回归**两类问题，全部是"看起来能跑、实际
> 埋着雷"的那种。最要紧的一条：微信 OCR 的 DLL 加载前**完全不做校验**，往
> `%APPDATA%\QuickAchieve\wechat-ocr\` 放一个同名 DLL 就能被加载执行，配合
> 「以最高权限开机自启」的计划任务就是普通用户 → SYSTEM。其余是窗口拖不动、
> 设置搜索回车跳错项、凭据明文发给前端等。界面与配置格式一字未变，覆盖 exe
> 即可升级。

**SHA256: 见文末（由 CI 对构建产物现算）**

## 一、微信 OCR 的 DLL / exe 加载前零校验（权限提升）

### 发生了什么

`src/wechat_ocr.rs` 拿到路径后直接 `Library::new` + `transmute` 13 个符号，
**没有任何签名或哈希校验**。而搜索路径里有三处是普通用户完全可写的
（`%APPDATA%\QuickAchieve\wechat-ocr`、`%APPDATA%\Tencent`、调试逃生口指定
目录），`find_mmmojo()` 更是"递归 4 层、第一个命中即用"。

攻击链是：往 `%APPDATA%\QuickAchieve\wechat-ocr\` 放一个 `mmmojo_64.dll` →
下次 OCR 加载并执行它 → 计划任务以最高权限启动 → **普通用户拿到 SYSTEM**。

`WeChatOCR.exe` 是同一个信任边界上的另一半：它会被交给 mmmojo 去 **spawn**，
以前同样零校验。只修 DLL 不修 exe 等于白做——攻击者放自己的 exe，旁边摆一份
从真微信拷来的带合法签名的 DLL，DLL 那道门是过的。

### 改了什么

- **加载前必须过裁决**（`dll_load_verdict`），两条规则：
  1. 有有效签名**且签名者 CN 在白名单内（全等）** → 放行，不看路径；
  2. 否则只有落在 `Program Files` 下才放行 —— 不在就是拒绝，没有例外。
- **denylist 翻成 allowlist**。旧实现是"不在 5 个坏目录里就算好"，于是
  `D:\software\WeChat`（中国用户极常见的自定义安装位置）、HKCU 注册表派生的
  任意路径、UNC 路径全都被判成"可信位置"。
- **路径按组件比较**，不是字符串前缀。否则 `C:\Program FilesEvil\...` 会被判成
  在 `C:\Program Files` 之下，allowlist 被完整绕过。
- **可信根改用 `SHGetKnownFolderPath`**，不再读环境变量 —— 同用户的低完整性
  进程只要 `setx ProgramFiles "C:\Program FilesEvil"` 就能把可信根整个挪走。
- **CN 白名单是全等匹配**，不是 `contains("tencent")`。后者之下，攻击者只要
  注册一家名字里含 tencent 的公司就能签发有效证书（CA 只验公司存在）。
  全等把门槛提到"冒充腾讯的法定名称"，那在 CA 的组织验证阶段就会被拒。
  本机实测腾讯的 CN 只有两种（括号前有空格 / 无空格），白名单两条都覆盖。
- **exe 与 DLL 共用同一个裁决函数**，避免哪天有人只改了 DLL 那份、exe 这条
  路悄悄回到"无校验"。

正常用户不受影响：本机 4 个真实文件（微信 4.2 / QQ 9.9 / 微信 3.9 的 DLL 与
exe）全部带有效腾讯签名，走规则 1 直接放行，**不看安装路径**。

## 二、无边框窗口拖不动（lock / update 两页）

`lock.html` 与 `update.html` 调用 `startDragging()`，而 `__qs_window_op` 这个
命令**全仓只有 `src/bridge.js` 在发**，Rust 侧零实现 —— 前端拿到「未知命令」，
还被 `catch(_){}` 静默吞掉。用户看到的就是锁屏页和更新页**拖不动**。

改法：Rust 侧实现 `start_dragging`（`WM_NCLBUTTONDOWN` + `HTCAPTION`）与
`set_always_on_top`；门禁 `check-cmd-map.js` 追加扫描 `src/bridge.js`（它原来
只扫 `ui/`，所以这条逃过了发布门禁）。

## 三、设置搜索：方向键选第 3 项，回车跳到别的设置

`paint()` 里有 `.sort(score)` + `.slice(0,20)`，Enter 分支只 `.filter()` ——
两个分支算出来的列表不一样，回车跳的是"另一个设置项"。

改法：抽 `computeHits(q)` 两处共用，保证"看到的"和"回车跳的"是同一份。

## 四、凭据明文发给前端

`get_config` 原本把 `backupPassword` / `webdavPass` / `githubToken` / 全部
`ocrCreds` / `transCreds` **明文**发给每个页面，还附带最多 6MB 的 `dirIcons`。

改法：新增 `mask_credentials` / `drop_heavy`，按窗口 label 裁剪 —— 主窗口拿
脱敏版，只有真正需要的页面才拿完整版。前端每页开机自己 `invoke('get_config')`，
所以单改 broadcast 不够，`qa-macros` 里的上下文判定也一起补了。

## 五、每条命令被套上 30 秒硬超时（v3.0.5 自己引入又修掉的回归）

给 `invoke()` 加 30s 超时的本意是"后端卡住时别让界面一直转圈"，但注释声称
"慢命令由调用方传更长上限"是**假陈述** —— 全仓没有任何一个调用点传了第三个
参数。于是 30s 实打实套在了每一条命令上，而下面这些后端超时全都超过 30s：

`update_install`（下载，分钟级，前端报错而软件其实已装好）、`trans_run`
（25~90s）、`ocr_rerun`（90s）、`ai_matting` 模型下载（**1800s = 30 分钟**）、
文件对话框类（同步命令阻塞主线程，回复送不回来）。

改法：超时改成 **opt-in** —— `opts.timeoutMs` 缺省就不挂定时器，完全恢复改动
前的行为；只保留 `PENDING_MAX=128` 的条目上限防泄漏。

## 六、panic 现场的配置可能丢，且日志里一个字都没有

`flush_saves_for_panic` 在拿不到锁时**裸 `return`** —— 用户刚改完、最多 200ms
内的配置改动丢了，而日志里完全看不出来。补了一行**同步**日志（panic 之后
进程马上退出，异步队列那行会直接丢）。

## 七、引擎表双真相源

`ui/data/engines.json` 与 `engines.json.gz` 各自漂移：758 条叶子中 URL 差 1 条、
iconFile 差 346 条（全部指向不存在的文件）。`json` 那条 URL 被项目改名误伤成了
`QuickAchieve.jspa`（Apache JIRA 的真实地址是 `QuickSearch.jspa`）。

改法：`.gz` 改成 `build.rs` 的构建期产物（`flate2` 写入 `OUT_DIR`），仓库里
不再提交；`verify-engines.js` 新增"仓库里不许有 gz"的断言。

## 八、其它

- **键盘/鼠标钩子**：`mouse_proc` 在 `WM_LBUTTONDOWN` 里调 `GetGUIThreadInfo`
  （跨进程同步调用）会踩 300ms `LowLevelHooksTimeout`；事件通道无界、1000Hz
  堆积。改成有界 `SyncSender` + `try_send` + 丢弃计数，`Down`/`Up` 走独立
  **无界**通道永不丢，坐标改 `AtomicU32`。
- **自动更新**：`QS_UPDATE_API` / `QS_UPDATE_WEB` 等 5 个读取点全部走逃生口
  门（release 下彻底消除分支）。
- **删掉两处 `Access-Control-Allow-Origin: *`**。
- **可访问性**：focus-visible 特异性被 6 处 `outline: none` 架空、10 个滑块
  全仓无 focus 规则 —— 一并补齐；`prefers-reduced-motion` 生效但**豁免**转圈
  动画（那是"识别中"的唯一持续信号）；`ocr.html` 对比度从 2.43:1 提到 AA。
- **WebDAV**：用户显式写 http 时给出明文警告（不降级，只提示）。
- **配置写盘**：`set_setting` / `set_settings` 不再持锁同步 `save()`，改
  `save_deferred`；`autostart::apply()` 提到锁外。
- **panic hook** 接入 `flush_saves_for_panic`。

## 验证

- `cargo test`：**580 passed / 0 failed / 2 ignored**
- `node tools/check-all.js`：5/5（UI 金丝雀 874/874、页面冒烟 56/56、命令表
  一致、英文残留 4≤5、设置项 0 问题）
- `check-bridge-timeout.js` / `check-cmd-map.js` / `verify-engines.js` /
  `theme-consistency-check.js` 全绿
- 微信 OCR 未误伤：本机 4 个真实签名文件白名单全部命中

## 已知遗留

- `SetConsoleCtrlHandler` / `WM_ENDSESSION` 两条退出路径不 flush 待写配置
- 仓库缺 `.gitattributes`，行尾漂移可能复现
- CN 白名单只覆盖本机实测的两个签名主体（腾讯换主体时拒绝日志会打出实际 CN）
- `真实腾讯二进制必须过CN白名单` 这条测试硬依赖本机装了微信/QQ —— 没装的
  CI 上 `cargo test` 会红。这是有意取舍：宁可红也不要静默空壳。白名单的**语义**
  由另一条环境无关的测试守（`白名单本身必须全等且覆盖两种腾讯CN`）。
