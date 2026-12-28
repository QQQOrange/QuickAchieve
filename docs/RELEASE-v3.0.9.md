# Quick Achieve v3.0.9

> 这一版是一次**整机体检后的系统修复**：主线程上的同步重活（联网校验、读盘恢复、
> 清备份、查自启）全部挪出主线程；钩子回调瘦身并消除跨手势位移竞态；IPC 队列加上限、
> 同步命令兜 panic、锁屏门控统一收口；剪贴板历史改为去抖落盘；OCR 结果推送不再每帧
> 重编整张 base64 图；启动后把前台还给用户原来的窗口，并补上一条 Windows 启动通知。
> 配置格式未变，覆盖 exe 即可升级。

**SHA256: 4244BC90D52AE45BC52B31578F59D5068EBDF86EEA42BFE751D0B0FD9201EE82**

## 一、主线程不再被同步命令冻住

### 用户看到的

- 设置页刚打开时偶尔整窗卡住、输入框打不进字，过几秒又好了；
- 点「验证 Token」「刷新汇率/限额」时界面转圈甚至像死机；
- 恢复备份、导入配置、查看备份信息、清理旧备份期间界面完全无响应；
- 检查开机自启状态偶尔卡顿。

### 根因

Tauri 兼容层的 `run_ipc` 对**同步命令**直接在主线程（窗口消息循环所在线程）里调用，
而这些命令里有同步 `ureq` 网络请求（超时 15s）、大文件读盘 + Argon2id 解密（几百毫秒）、
目录扫描/删除、`recv_timeout` 等待。主线程一被占住，所有窗口消息、钩子消费、重绘全部停摆。

原来的守卫测试只扫 `main.rs`，其它模块里的同步命令完全在雷达之外。

### 改动

- 改为 `async fn`（由 `t.rs` 丢进工作线程，主线程只收结果）：
  `verify_github_token`、`github_rate_state`、`update_restart`、`restore_backup_file`、
  `import_config`、`backup_info`、`clean_old_backups`、`autostart_state`、`autostart_repair`。
  - `import_config`：文件选择框仍留在主线程（rfd 要求），选完路径后读取、大小上限
    校验（32MB）、暂存、恢复全部放到后台线程（`import_config_from_path`）。
  - `update_restart` 拆出 `update_restart_impl()`，同步调用方（`binwatch`）走实现函数。
- 新增测试 `other_modules_sync_commands_must_not_block_the_main_thread`：
  对 11 个定义了命令的模块做同一套扫描，把睡眠、同步网络、等子进程、同步读盘都列为
  阻塞特征；白名单只保留必须在主线程弹框的 rfd 命令与 `fav_send` 的短等待。

## 二、IPC 队列、锁屏门控与 panic 兜底

- **队列上限 512**：主线程跑模态框/长命令期间前端狂发请求（如尺寸重报循环）时，
  原来队列无界增长；现在满了就淘汰最老一条并回一条明确的错误（`主线程繁忙，请求排队已满被丢弃，请稍后重试`），不会让前端永远等不到回包。
- **同步命令也兜 panic**：原来只有 `async` 分支有 `catch_unwind`，同步命令 panic 会直接掀翻主线程；
  现在同样捕获并回复 `命令 xxx 内部出错（已捕获，详见日志）`。
- **锁屏门控统一到 `run_ipc`**：命令分发前统一检查 `locked_now()`，只放行
  `LOCK_ALLOWED`（校验启动密码、锁定态退出、读配置、窗口操作等），并写日志；
  不再依赖每个命令自己记得判断。
- **窗口事件**：全局 `Builder::on_window_event` 注册的回调（`BUILDER_WIN_EVENT`）
  此前只存不调，锁屏窗拦截关闭、设置窗关闭改隐藏、OCR 尺寸记忆都成了死代码；
  现在随 `handle_window_event` 逐窗口派发前统一触发。
- **`WebContext` 全进程单例**：原来每建一个窗口就 `Box::leak` 一份 WebView2 环境；
  改为线程内缓存同一份引用，反复开关设置/OCR/更新窗口不再泄漏。

## 三、钩子回调瘦身 + 位移快照随事件走

- 低级鼠标钩子回调里不再做 `text_surface_at`（要 `GetGUIThreadInfo` 等窗口查询），
  只记起点坐标与修饰键；「起点是不是文字表面」挪到消费线程在判选区前现算。
  钩子回调必须远低于系统 300ms 的 `LowLevelHooksTimeout`，否则会被系统静默摘钩。
- 最大拖动位移改为在钩子里、`WM_LBUTTONUP` 入队前当场 `take_move_max()`，
  随 `Ev::Up(x, y, t, ctrl, mdx, mdy)` 一起带走；消费侧不再在收到 `Up` 后再去读共享原子，
  消除「两次手势挨得极近时拿到下一次手势位移」的窄竞态。
- 新增单测 `位移快照随事件走不受下一次手势影响`，并把旧文档里的「已知竞态，不改」更新为已消除。

## 四、启动与弹出：前台归还、启动通知

- **建完横条窗把前台还回去**：WebView2 初始化会把前台记到屏外横条窗头上，
  启动后系统里处于激活状态的是这个看不到的窗，其它程序收不到键盘焦点/划词钩子相关状态。
  现在建窗前记下原前台窗口，建完对账：若前台确实被横条窗占了且有可用外部前台，就归还，
  并落日志（`bar: 建窗后前台被横条窗占走了…`）。
- **每次启动弹一条 Windows 系统通知**：「Quick Achieve 已启动 · 软件已在后台运行」。
  走托盘 `Shell_NotifyIconW(NIF_INFO)` 原生通知；隔离/压测实例不发，全新安装马上会弹引导时
  也不重复发；`trayhost::balloon` 改为返回是否被系统接受，失败时退回应用内提示并记日志。

## 五、配置广播按需构造 + 图标缓存上限

- `broadcast()` 先探测当前开着哪些窗口，再决定构造哪种 JSON 形状：
  只有轻量窗口（横条/网格等）时不再构造并序列化整份含敏感字段的配置；
  settings 走完整视图 → 脱敏；bar 走脱敏视图 → 去掉重字段；都没有则直接发轻量视图。
- 新增 `config_view_lite()` / `build_view(cfg, heavy)`：轻量视图跳过设置页目录图标扫描
  （`dirIcons`，要读大量图标文件），同时保留 `overrideIcons`（横条与懒加载面板都要读它）。
- `ICON_URL_CACHE` 加 256 条上限，到顶整体清空，不再随图标文件改动无限增长。
- `reemit_theme_to_bar()` 先作废 800ms 主题记忆（`theme_memo_invalidate`）再重算，
  用户改主题后补发给已开面板的那一次不会再拿到旧明暗。
- `tools/check-settings.js` 的配置键对账改为定位 `fn build_view(`（找不到再退回
  `fn config_view_of(`），继续保证「滑块 ↔ HTML ↔ 配置」逐项一致。

## 六、剪贴板互斥与历史落盘

- `cliphist` 轮询改走 `clipboard_poll_text()`：`try_lock` 拿不到 `CLIP_LOCK` 就跳过本轮，
  有待还原的延迟快照（`deferred_pending()`）时不读 —— 不再和「复制取词 / 还原剪贴板」抢剪贴板。
- `restore_deferred` 的后台调用改用 `restore_deferred_locked()`（全程持 `CLIP_LOCK`）。
- 剪贴板历史落盘改为**去抖 + 后台线程**：调用方只发通知，`qs-cliphist-io` 线程
  在 300ms 窗口结束后把最新全量快照原子写一次；清空或关掉落盘时通过 `EPOCH` + 写锁
  作废在途写，避免「刚清空又被写回来」；退出时 `shutdown_common` 调 `flush_now()`
  同步补写，最后一条历史不丢。

## 七、OCR 链路内存与推送优化

- **取消框选即作废在途识别**：`ocr_cancel` 现在递增 `OCR_PNG_GEN`，上一轮最长 60s 的
  在途请求回来后会被既有代次校验丢弃，不会再在用户按 Esc 后几秒又冒出结果窗。
- 分段展示文本缓存 `OCR_PARTS_CLEAN`：同一轮识别的多帧推送/整理开关切换/切引擎
  不再每次把每家原文重新清理一遍；换图或关闭结果窗时清空。
- 结果图片改用 `Arc<Vec<u8>>` 共享，并缓存 data URL（`OCR_LAST_IMG_URL` + 版本号）：
  同一张图的多帧推送不再重复 base64 整张图；`qs://ocr-result` 仅在图片版本变化或页面
  刚就绪时带 `image` 字段，前端没收到该字段就保留现图；`qs://ocr-text` 与当前文字
  相同则跳过整页重渲染。
- base64 编码改为直接写入目标缓冲（`config::push_base64`），OCR 上传表单直接把
  「base64 再 urlencode」编成终态，长度预检用公式不再先整张编一遍；十六进制改查表直写。
  大图上传少分配两份 MB 级临时字符串。
- 抓屏复用 GDI 内存 DC + 位图（`GrabScratch`，尺寸变化才重建，离开作用域析构释放），
  连续抓同尺寸区域不再每次建删位图。
- 微信 OCR 临时图写入后立即关闭句柄再发请求（句柄未关或带 delete-on-close 会被
  WeChatOCR 返回 -1），由 `TempImageFile` 的 `Drop` 保证正常/失败/提前返回都清理临时图；
  临时目录缓存为 `OnceLock`。

## 八、子进程等待加超时

- `win::run_hidden` 原来 `.output()` 等子进程结束且没有上限（计划任务/外部命令卡住就永久挂起）：
  现在 stdin 置空、stdout/stderr 各开抽水线程防管道写满，主循环 15ms 轮询，
  超过 8 秒强杀并记日志 `run_hidden: … 超时…`。

## 九、前端一致性与可见反馈

- **热键匹配单一来源**：新增 `window.qsHotkeyMatches(e, spec)`（`ui/shared.js`），
  设置页与横条/网格页的 `hotkeyMatches` / `gridHotkeyMatches` 统一委托过去；
  词表与 Rust `win::parse_hotkey` / `parse_main_key` 对齐（ctrl/control、alt/menu、
  win/super/meta、spc、esc、del、pgup/pgdn、方向键、numpad 走 `e.code` 等）。
  设置页热键录制补上 `e.repeat`、`e.isComposing`、`keyCode === 229` 守卫，中文输入法组词时不再误记。
- **字母徽标配色单一来源**：`window.qsHashColor` / `QS_LETTER_PALETTE` 收进 `shared.js`，
  设置页与横条各自那份重复的 `LETTER_COLORS` / `hashColor` 删除并委托过去。
- `settings.js` 里 `w-ocrDep` 的错误串补 `aiEsc` 转义，不再把原始错误文本当 HTML 插进页面。
- `bar.js` 的 `unhandledrejection` 除写日志外，在横条上给一条可见提示（`操作失败：…`），
  和设置页的处理对齐，不再「点了没反应」。
- 强调色/徽标回退色统一为 `#3B7DFF`（`bar.css` 17 处、`settings.css` 8 处，原来混用
  `#4C8DFF` / `#2563EB` / `#3b82f6` / `#4E6EF2` / `#6B7280`）。
- `theme.css` 清掉两处裸 CR 字节。

## 测试与验证

- `cargo test -- --test-threads=1`：589 passed / 0 failed / 3 ignored；
  新增跨模块同步命令阻塞守卫、钩子位移快照随事件走等用例。
- `node tools/check-all.js`：UI 金丝雀 884/884、页面冒烟 56/56、命令表一致、
  英文残留 4 条（上限 5）、设置项一致性 0 问题。
- `node tools/theme-consistency-check.js`：全部通过。

## 升级方式

覆盖 `QuickAchieve.exe` 即可，配置与数据目录不变（`%APPDATA%\QuickAchieve`）。
