# 更新记录

> 格式：按版本倒序，每个版本给出发布日期与分类条目。
> 中文介绍：[README](README.md) ｜ 英文：[README.en.md](README.en.md) ｜ 帮助：[中文](docs/HELP.md) / [English](docs/HELP.en.md)

---


## v3.0.11 — 2026-12-28

> 修复横条右键回归：横条显示后右键点击横条应直接展开「更多引擎」页。
> 根因是钩子主路在本机收不到 WM_RBUTTONDOWN，唯一生效的 70ms 轮询兜底会漏掉快速右键；
> 轮询收紧到 10ms，并在页面里补了不经过全局钩子的 mousedown（按下沿）兜底。

### 横条右键修复

- `src/main.rs` `spawn_bar_away_guard`：横条显示时的采样间隔 `TICK_SHOWN_MS` 70ms → 10ms；
  轮询命中右键按下沿后按落点分流：落在横条实体发 `qs://rclick`，落在横条外收起横条
  （收藏面板钉住时忽略），与 `Ev::RDown` 臂语义一致。
- `ui/bar.js`：`qs://rclick` 的判定抽成 `handleBarRclick(x, y, src)`，钩子 / 轮询 / 页面内
  三条来源共用同一套逻辑与 150ms 去重窗；新增 `mousedown`（button===2，按下沿）页面内兜底，
  `contextmenu` 只在没有对应 mousedown 时兜底并始终压掉原生菜单；`inBarHitBox` 与 Rust
  `is_bar_inner` 使用同一套包围盒（透明留白不算横条）。
- 回归护栏：`v3011_rclick_guard` 两条 Rust 静态断言（采样间隔 <= 20ms、横条内外两种落点
  分支都在）；`tools/test-ui.js` 新增 6 条 jsdom 用例覆盖页面内右键兜底与去重。

### 测试

- `cargo test -- --test-threads=1`：593 passed / 0 failed / 3 ignored（含新增 v3011_rclick_guard 两条护栏）
- `node tools/test-ui.js`：890 / 890 通过；`tools/test-pages.js` 56 / 56；
  `check-all.js` / `theme-consistency-check.js` / `check-cmd-map.js` 全部通过。

## v3.0.10 — 2026-12-28

> 收尾版：修 binwatch 在旧 exe 被改名 `.old-*` 后永不交班；自动取色改后台异步判定；
> CSS 语义色收敛到令牌并在检查脚本里加防回潮断言。

### 交班与更新

- `binwatch_tick` 新增 `old_backup_original_name` / `binwatch_probe_path`：
  当前 exe 被部署脚本改名成 `QuickAchieve.exe.old-X.Y.Z` 时，优先探同目录原路径的
  exe 版本，不再读到自己这一版导致永不交班；读不到版本时记一次日志。

### 自动取色

- `autotheme::cached_for_foreground()` 只读 3 秒缓存不抓屏；`current_theme()` 未命中
  时先按系统偏好显示，并由 `warm_autotheme_async()` 在后台线程判定，成功后作废主题
  记忆并补发 `qs://theme`。1.5 秒冷却 + 在途去重，避免判不出来的画面反复抓屏。

### 界面配色令牌

- `theme.css` 新增 `--accent-2`、`--tag-open-fg/bg`、`--tag-hot-fg/bg`（四段齐全）；
  `settings.css`、`bar.css`（`--qs-tag-open-*` / `--qs-tag-hot-*` / `--qs-danger`）
  的对应硬编码色值全部改走令牌；删除 `settings.css` 里重复的 `--ok/--warn` 令牌块。
- `tools/theme-consistency-check.js`：新令牌纳入深色逐值比对、新增浅色/强制亮色齐全检查
  与「组件样式不再硬编码语义色」防回潮检查。

### 测试

- `cargo test -- --test-threads=1`：591 passed / 0 failed / 3 ignored。

## v3.0.9 — 2026-12-28

> 全面审查后的系统修复批次：主线程清掉所有同步重活；钩子瘦身、IPC 队列与锁屏门控收口；
> 剪贴板历史去抖落盘；OCR 推送/编码/抓屏减内存；启动归还前台并加系统通知；
> 前端热键与配色收成单一来源。

### 主线程与 IPC

- `verify_github_token`、`github_rate_state`、`update_restart`、`restore_backup_file`、
  `import_config`、`backup_info`、`clean_old_backups`、`autostart_state`、`autostart_repair`
  全部改为 `async`（同步网络/读盘/解密/扫目录不再压在主线程上）。
- IPC 队列加 512 上限，溢出淘汰最老一条并回明确错误；同步命令分支也 `catch_unwind`；
  锁屏门控在 `run_ipc` 统一检查并只放行白名单命令。
- `BUILDER_WIN_EVENT`（全局窗口事件）接通；`WebContext` 改为全进程单例，不再每窗 `Box::leak`。
- 新增跨模块守卫测试：其它 11 个模块里的同步命令禁止包含睡眠/同步网络/等子进程/同步读盘。

### 钩子与输入

- 钩子回调不再查 `text_surface_at`，挪到消费线程；位移快照随 `Ev::Up` 携带，消除跨手势竞态。

### 启动 / 弹出 / 通知

- 建完横条窗后把前台归还给原来的外部窗口，避免启动后被屏外横条窗占住激活状态。
- 每次启动发一条 Windows 原生通知（托盘 `NIF_INFO`）；隔离/压测实例与全新安装引导时跳过；
  `trayhost::balloon` 返回是否成功，失败退回应用内提示。

### 配置与资源

- `broadcast()` 按已开窗口决定构造全量/脱敏/轻量三种形状；新增 `config_view_lite()`
  轻量视图跳过目录图标扫描；`ICON_URL_CACHE` 上限 256；改主题先作废 800ms 主题记忆。

### 剪贴板与历史

- 历史轮询走 `clipboard_poll_text()`（`try_lock` + 延迟还原期间不读）；延迟还原持锁。
- 剪贴板历史落盘改为 300ms 去抖 + 后台写线程，清空/关掉落盘作废在途写，退出时同步 flush。

### OCR

- 取消框选作废在途识别（代次 +1）；新增分段展示文本缓存；结果图 `Arc` 共享 + data URL 缓存 +
  只在图片变化帧带 `image`；`qs://ocr-text` 与当前文字相同则跳过重渲染。
- base64 直接写入目标缓冲（`push_base64` / 就地 urlencode / 查表 hex）；抓屏复用 GDI 资源；
  微信 OCR 临时图写完即关句柄并由 `Drop` 清理。

### 其它

- `win::run_hidden` 加 8 秒超时与双管道抽取线程，超时强杀并记日志。
- 前端 `qsHotkeyMatches` / `qsHashColor` 统一到 `shared.js`；设置页热键录制补 IME/长按守卫；
  `w-ocrDep` 错误串补 HTML 转义；横条 `unhandledrejection` 给可见提示；
  CSS 强调色回退统一为 `#3B7DFF`；`theme.css` 清掉两处裸 CR。

## v3.0.2 — 2026-12-03

> 修复 v3.0.1 引入的方形背景回归：横条与网格页回到普通的实色圆角底板，不再使用任何系统材质。

### 修复

- **移除 DWM 薄亚克力**（`SetWindowCompositionAttribute` + `ACCENT_ENABLE_ACRYLICBLURBEHIND`）。
  它按**窗口矩形**上材质，不认识 CSS 的 `border-radius`，圆角外面因此被填成一块方框；
  横条与网格页共用同一个窗口，所以两处同时出现。v3.0 的方向本来就是"不用玻璃/亚克力"，
  这次把整条链路（前端 invoke、Rust 命令、win.rs FFI）一起删掉，不留死代码。
- **横条底色 alpha 恢复为 1（实色）**，`--qs-bg-fill` 不再乘 0.55；
  「横条不透明度」仍是唯一的透明度控制。
- 测试断言同步恢复（`tools/test-ui.js` 两处 alpha=1），并做了反向验证：
  把实现改回 0.55 时这两条断言会失败。

### 工具

- `tools/release.ps1`：控制台固定按 UTF-8 解码 Node 输出，且不再用带 BOM 的 UTF-8
  污染 `git credential fill` 的 stdin —— 修掉发版第 2 步（中文判定读成乱码）与
  第 6 步（`missing protocol field`，tag 已推但 Release 建不出来）的两处失败。


## v3.0.1 — 2026-12-03

> 安全与数据保护批次：堵住三条「不可信输入 / 远端产物」链路，补齐破坏性操作的护栏，
> 顺手修掉横条主题切换失败与主线程上最长可冻十余秒的命令。

### 安全

- **AI 抠图运行库**：`onnxruntime.dll` 的下载与磁盘就绪判定都改为核对 **SHA256**
  （以前只比字节数 —— 同尺寸替换可绕过）；zip 兜底解出的 dll 同样校验。
- **自动更新**：更新包没有提供 SHA256 时**直接拒绝**，不再降级成「只比大小」。
- **导入配置**：外部软件逐条清洗（非法地址丢弃，启动参数与管理员身份不随文件导入）；
  文件含「外部软件 / 密钥 / 备份设置」分组时，灌键前必须二次确认。
- **`--clean-webview`**：只允许删除 `%TEMP%\QuickAchieve-WebView2-*`，
  不再「命令行传什么就递归删什么」。

### 修复

- **「恢复全部默认」**：加二次确认并列出会丢失的内容；保留备份密码与启动密码；
  同时关闭开机自启 / 提权偏好；从设置搜索的直达动作里移除。
- **横条主题切换**：修掉 `isDark` 未定义导致的异常 —— 以前每次切主题都会中断
  `syncBarBg`、留下 `qs-instant` 类（过渡动画永久失效），薄亚克力背景一次都不生效。
- **`glassRefit` 悬空调用**：删掉两处调用（每次拖动 / 改窗口尺寸都会写一条 JS 报错）。
- **网页标题抓取等 4 条命令改异步**：不再占主线程（最坏可冻结十余秒）。
- 导入后清理因 id 重发而悬空的应用哨兵。

### 变更

- 新装默认 OCR 引擎改为**本地 Windows OCR**（离线、免费、无需 Key）。
- `QS_LITE_PORTABLE` 改为显式 feature：发布构建不再走测试版分支
  （旧配置迁移、开机自启、日志策略恢复为正式版行为）。

### 文档

- README / 帮助删除液态玻璃与磨砂残留；PRD 标注为历史归档。

## v3.0.0 — 2026-11-25

> 减法的版本：回退到 v2.23.129，把「液态玻璃」和「磨砂」两套横条外观整体摘除。
> 横条只剩一种外观 —— 主题底色 + 横条不透明度。版本号跳到 3.0 划界。

### 移除：两套横条外观

- **液态玻璃**整套：ui/glass.js（1039 行 WebGL2 渲染器）、src/glass.rs
  （600 行 BitBlt 抓屏层）、glass_take / glass_capture / glass_exclude
  三个 IPC 命令、qs://glass 事件、index.html 的画布。
- **磨砂**整套：ar.css 的 --qs-blur 一族与 [data-blur] 的 backdrop-filter、
  静态雾面 ::before（乳白薄纱 + feTurbulence 颗粒）、--qs-bar-fill /
  --qs-frost-veil 两条磨砂专用变量、shared.js 的 qsBlurPx / qsBlurTone。
- **11 个配置字段**：ar_glass / ar_glass_refraction / ar_glass_bevel /
  ar_glass_frost / ar_glass_aberration / ar_glass_spec / ar_glass_tint /
  ar_glass_live / ar_glass_fps / ar_blur / ar_bg_alpha。
- **设置页**：「横条样式」三分段、「玻璃预设」两档、6 颗玻璃滑块、磨砂强度、
  底板透明度、实时折射、刷新帧率档位，以及它们背后的推导与绑定
  （qsBarStyle / syncStyleUI / GLASS_PRESETS / indBarStyle / indGlassFps …）。
- **帮助文案**：讲「样式三选一 / WebGL2 / 抓屏隐身」的段落改写成只有一种外观。

合计 **18 个文件，-2761 / +177 行**。

### 保留

- **抓屏原语**挪进新的 src/screencap.rs（Snap / capture_rect /
  irtual_screen）—— 自动明暗判定（utotheme）还要用，那是功能不是外观。
- 横条不再调 SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)，
  **截图和录屏里能正常拍到横条了**。

### 兼容

老 config.json 里那 11 个字段变成未知字段被忽略，启动即默认外观，**不需要手动清配置**；
老备份恢复也灌不进去。

### 验证

- cargo test --release：511 passed / 0 failed / 2 ignored。
- 前端五项自检全过：UI 金丝雀 874/874、页面冒烟 56/56、命令表一致、
  英文覆盖残留 4 条（允许 5）、设置项一致性问题 0 条。
- 测试本身跟着改了：原来钉玻璃实现细节的十几条断言**反过来钉「不许再出现」**；
  三处 
unScripts(... 'ui/glass.js') 去掉（文件没了会抛异常，而那个异常会把
  后面所有断言静默跳过 —— 只报一条测试过程中不应抛异常，很隐蔽）。

---

## v2.23.129 — 2026-11-21

> 内置「欧路词典」查词引擎：不用自己配，装好就有一条；程序不在默认位置会自己找，
> 实在找不到就问你一句，顺手把程序自带的图标抠过来当引擎图标。

### 新增：内置软件引擎（欧路词典）

- 首次启动写入内置引擎「欧路词典」（id 固定 `eudic`，横条哨兵 `@app:eudic`，
  参数 `-w {query}`，类型「搜索」），并自动补进横条 —— 装完就能用。
- 只写一次（`Config.apps_builtin_seeded`）：用户把它删掉是他的决定，之后启动
  不再偷偷补回来。
- 找 exe 分四层：`ProgramFiles` / `ProgramFiles(x86)` / `LOCALAPPDATA` /
  `APPDATA` 下的 `eudic\eudic.exe`、两个默认安装路径、注册表
  `App Paths\eudic.exe`（HKCU + HKLM，新增 `win::app_paths_exe`）、
  开始菜单与桌面快捷方式（新增 `win::lnk_target` / `win::shortcut_exe_path`，
  绿色安装版只剩一个 `.lnk` 时全靠这一层）。
- 路径不在盘上时不再直接报「找不到这个程序」：弹一句问要不要现在指定，
  选完写回**同一个 id**（横条格子、图标键都不变），然后继续查词；
  整段在新线程里跑，不冻主线程。
- 启动后自动从 exe 抠一次图标（256px PNG 落 `icons/`，写
  `overrides["@app:eudic"]`）；已有图标不覆盖，失败只写日志。
- 设置页软件表单新增「从程序取图标」按钮（手动口子：换了 exe 或自动那次没取到时用）。

### 验证

- `cargo test --bin QuickAchieve`：513 项 / 511 passed / 2 ignored / 0 failed；
  新增 6 条单测（内置清单契约、只播种一次、同名不重复、探测路径必须真实存在、
  `.lnk` 解析拒绝非快捷方式）。

---

## v2.23.128 — 2026-11-21

> 软件引擎支持本机程序 + 启动参数 + 管理员启动：欧路词典这类
> `exe -w {query}` 的查词工具可以直接放进横条或网格页。

### 新增：本机程序软件引擎

- `ExternalApp` 增加 `args` / `admin` 字段；设置页软件表单新增「选择程序…」、
  「启动参数」和「以管理员身份打开」。
- 本机路径支持裸盘符（含空格）、`file:///C:/…`、UNC；保存时校验文件存在。
- 搜索词占位符支持 `%s` 与 `{query}`，本机程序走
  `ShellExecuteW(path, args, runas?)`，搜索词按命令行规则加引号。
- 横条 / 网格 / 全部引擎面板点软件格时，优先用输入框文字，其次划词。
- 网页 / 协议软件保持原契约：必须 `协议://`，搜索类必须 `%s`，
  不允许 args/admin。

### 验证

- `cargo test` 505 tests / 503 passed / 2 ignored；新增本机路径、参数占位符、
  搜索词加引号、args/admin 落库等单测。

---

## v2.23.127 — 2026-11-14

> 修「识别结果页里选中文字，点淘宝有时不搜索」：横条拿到的是空文本，
> 只打开了淘宝首页。原因是识别结果窗属于本程序，合成 Ctrl+C 被
> “前台是自己”的保护拦下，取词线程永远拿不到字。

### 修复：识别结果窗内选区直接交给横条

- 识别结果页的 `<textarea>` 在 `select` / `mouseup` 时把 `selectionStart..End`
  的文字通过 `ocr_page_selection_set` 交给后端。
- `start_capture` 发现触发目标就是本进程时，直接取这份页面选区文字弹条，
  不再走剪贴板 / UIA；最多等 60 ms，避免钩子比页面 select 事件早到。
- 横条拿到文字后，点淘宝等引擎就会正常带上查询词，不再只开首页。

### 验证

- 隔离实例：`--ocr-demo` 打开结果窗，选中 5 个字后触发取词，
  日志 `ocr-page: 识别结果窗选区 5 字` → `show_bar: 5 字` →
  `start_capture: 识别结果窗内选区 —— 直接用页面选区文字弹条`。
- `cargo test` 498 passed / 2 ignored；clippy 干净；`tools/check-all.js` 全过。

---

## v2.23.126 — 2026-11-14

> 修微信 4.1+ 上「微信 OCR」用不了：4.1 起微信把 OCR 收进
> `WeChatOcr.bin` 插件，不再释放独立的 `WeChatOCR.exe`。

### 修复：微信 4.1+ 的本地 OCR

- `wechat_ocr::detect()` 增加数据目录兼容引擎：
  `<数据目录>\wechat-ocr\WeChatOCR.exe` + `mmmojo_64.dll`。
  微信 3.9 的独立引擎仍可单独运行，放在这里就能被直接用上。
- 查找顺序：环境变量指定 → 数据目录兼容引擎 → 注册表/XPlugin 自动探测。
- 微信 4.1+ 不再释放 exe 时，错误信息会明确说明原因和放置位置，不再只报“没找到”。

### 说明

- 兼容引擎不随安装包分发（体积约 57 MB，且属于微信组件）；只在本机数据目录使用。
- 微信 3.9 用户仍走原来的 XPlugin 自动探测，不受影响。

### 验证

- `cargo test` 498 passed / 2 ignored；clippy `-D warnings` 干净。
- 用微信 3.9 的 `WeChatOCR.exe` + `mmmojo_64.dll` + `test_img/1.png` 实测，
  识别结果与图内文字一致。

---

## v2.23.125 — 2026-11-14

> 新增「微信 OCR（本地）」：直接借用微信 PC 端自带的离线识别模型，
> 不填 Key、不联网、不上传图片。

### 新增：微信 OCR（本地）

- 工程参考公开的 `wechat_ocr` 封装，把微信 `WeChatOCR.exe` + `mmmojo_64.dll`
  的调用翻译成 Rust（`src/wechat_ocr.rs`）：初始化 mmmojo 环境、启动子进程、
  通过 protobuf 发送图片路径、在 `kMMReadPush` 回调里收识别结果。
- 自动定位微信：注册表 `Tencent\WeChat` / `Tencent\Weixin` 的
  `InstallPath`，以及 `%APPDATA%\Tencent\WeChat|Weixin\XPlugin\Plugins\WeChatOCR`
  下版本号最大的 `WeChatOCR.exe`；`mmmojo_64.dll` 在 exe 祖先目录或微信
  安装目录里找。
- 设置 → 文字识别 的引擎列表新增「微信 OCR（本地）」，不需要 Key/模型；
  行上带「检测」按钮，直接显示本机能不能用、路径在哪里。
- 识别结果与其它引擎一样进入结果窗；并行识别、结果页切换引擎都照旧。

### 说明

- 需要装微信 PC 版（3.9 / 4.x），并至少启动过一次微信；模型随微信安装，
  不随软件打包。
- 微信 OCR 走的是本地子进程，失败会返回中文原因（没找到、dll 缺失、
  子进程 12 秒没连上等），不会静默。

### 验证

- `cargo test` 498 passed / 2 ignored；clippy `-D warnings` 干净。
- `tools/check-all.js`：UI 887/887、页面 56/56、命令表一致、设置项 0 问题。
- 新增 protobuf 编解码单测 3 条（请求字段、响应文本、未知字段）。
- 用参考项目自带的 `WeChatOCR.exe` + `test_img/1.png` 实测，识别结果与图内文字一致。


---

## v2.23.124 — 2026-11-14

> 修「网格页点 OCR 没反应」：WebView2 并发建窗时内层窗口会把外层环境
> 弄断（`RPC_E_DISCONNECTED 0x80010108`）。现在建窗串行化，框选窗口
> 失败会自动重试；连续失败给出明确提示，不再静默收起网格。

### 修复：网格页文字识别没反应

- 根因：`wry` 建 WebView2 时会泵消息；OCR 触发的 toast 可能在这个窗口里
  重入 `build()`，同一 user-data-dir 上并发创建环境，外层框选窗随之中断。
- `t.rs` 增加进程级建窗互斥 `BUILDING`：嵌套的第二次 build 立即返回
  `QS_WINDOW_BUILD_BUSY`，不再污染外层环境。
- 框选窗收到失败后自动重试（250 ms / 700 ms 两轮）；成功则照常进入框选。
- 连续 3 次失败时弹原生 MessageBox 说明「WebView2 连接断开，请重启」，
  不再让网格等 2.6 秒后无声消失。
- `RegionBuildGate` 移到模块级，避免源码契约测试把建窗点误判成 `drop`。

### 验证

- `cargo test` 495 passed / 2 ignored；clippy `-D warnings` 干净。
- `tools/check-all.js`：UI 887/887、页面 56/56、命令表一致、设置项 0 问题。
- E2E 4/4（away / frost / reset / search）。
- 隔离实例「网格 → OCR」正常建出框选窗（`region: built`）。

---

## v2.23.123 — 2026-11-13

> 自动取色才做明暗判定；固定亮色 / 暗色 / 跟随系统直接跳过。判定从 5 帧改成
> 「先 3 帧、判不出来再补 2 帧」，常见静态界面 255 ms → **77 ms**。

### 变更：只有「跟随页面」才抓屏

- `current_theme()` 改用 `autotheme::needs_detection(theme)` 判断，只有
  `theme == "page"`（自动取色）才调 `detect_cached()`。
- 亮色 / 暗色 / 跟随系统不抓屏、不等帧；真机验证固定亮色后
  `show_bar: 耗时 … 主题=0ms`，日志里没有新的 `autotheme:`。
- 显式亮/暗不再读系统日/夜间偏好，少一次注册表查询。

### 变更：自适应帧数

- 快速路径先抓 **3 帧**（帧间隔 30 ms）；`decide()` 能判出深浅就立即返回。
- 判不出来（视频 / 动画 / 灰区）才补到 **5 帧**（间隔 55 ms），保留原来的稳定性。
- 真机实测：静态界面 `主题=77ms`（原来 255 ms）；判不出来的场景约 207 ms。
- 3 秒缓存不变，同一窗口连续划词仍是 0 ms。

### 验证

- `cargo test` 495 passed / 2 ignored；clippy `-D warnings` 干净。
- 新增单测 `只有跟随页面才需要抓屏判定`、`三帧静态界面就够判`。
- E2E 4/4；真机固定亮色验证无 `autotheme:` 日志。

---

## v2.23.122 — 2026-11-13

> 三项一起做：继续拆 `main.rs`、性能优化、改善 Chrome / Electron 取词（不用 OCR）。

### 结构

- 选区相关代码全部搬进 `src/selection.rs`（875 行）：剪贴板三级通道、编辑控件、UIA、确认、补字、终端保护。
- 取词调度搬进 `src/capture_flow.rs`（313 行），横条收起/挂起搬进 `src/bar_lifecycle.rs`（139 行），
  横条展示搬进 `src/bar_show.rs`（344 行），几何判断搬进 `src/bar_geo.rs`（70 行）。
- `src/main.rs` 25,033 → 23,429 行；函数签名与行为不变。

### 修复

- **取词焦点交还**：新增 `win::gui_focus()` / `win::focus_for_copy()`，复制前把前台与键盘焦点交回目标
  窗口自己的焦点子窗；重试前再交还一次。解决横条异步抢焦点后 Ctrl+C 打空的问题。
- **液态玻璃恢复**：`ui/glass.js` 补回 v2.23.85 被删掉的 `isFrost()`；此前每次 `draw()` 都抛
  `ReferenceError: isFrost is not defined`，画布停更，玻璃样式看起来不生效。

### 性能

- 自动明暗判定加 3 秒缓存（按前台窗口 + 只缓存判出来的结果）：同一页面连续划词
  `主题` 从 255 ms 降到 0 ms，横条端到端 265 ms → 9 ms。
- WebView2 旧缓存清扫移到后台线程，不再挡在第一个窗口创建之前。
- 热路径去掉整份 `Config` 克隆（收藏夹 dataURL 可达数 MB），改为 `cfg_with` 窄读。

### 验证

- `cargo test` 493 passed / 2 ignored；clippy `-D warnings` 干净（仅 vendored `ureq` 一条 warning）。
- E2E 4/4（away 5 / frost 11 / reset 6 / search 9）；UI 金丝雀 887/887；页面冒烟 56/56。
- 真机：Edge 文本框“先弹空条 → 后台复制补字”拿到 113 字；连续划词第二次端到端 9 ms；
  玻璃绘制无 JS 报错。

---

## v2.23.121 — 2026-11-13

> 按你的要求：备份只留最近 10 份、其余全删；选区取词不再用屏幕 OCR 兜底。

### 变更：备份固定保留 10 份

- `src/config.rs` 新增 `MAX_BACKUPS = 10` 与 `prune_backups(dir, keep)`，按文件名括号里的
  时间戳倒序保留最新 10 份，其余删除；只处理 `config.auto(...)` / `config(...)` /
  `config.before-*`，用户放进备份目录的其它文件不碰。
- 去掉原来按“完整度”保护的轮转（每次保存要解密目录里每一份，目录涨到 203 份 / 63 MB）。
- 排序键用 `backup_stamp_of(name)` 取括号内时间戳，避免 `config(...)` 与 `config.auto(...)`
  前缀不同导致删错。
- `save_to()` 与 `backup_once()` 落盘后都裁剪；删除无引用的 `backup_quality_cached`。
- 诊断页「备份份数」只数备份族（含旧版 `config.broken/wiped` 存档），与「10 份」口径一致。
- ⚠️ 升级后第一次保存 / WebDAV 同步会把现有 203 份裁到 10 份，不可恢复；要留的先拷走。

### 变更：选区不再 OCR 兜底

- 删除 `post_ocr_fill()` / `ocr_region_text()` 及全部调用点。
- 终端起点：不发 Ctrl+C（SIGINT 会打断命令）、不截屏、不弹。
- 复制 / UIA 失败：提示一次“该软件不支持划词取词”，不补字。
- `bar_need_text` 只保留“空条是否延迟弹”的语义；显式 OCR 功能不受影响。

### 验证

- `cargo test` 492 passed / 2 ignored；clippy 干净（仅 vendored ureq 一条 warning）；release 构建成功。
- 新增 `config::prune_tests::keeps_newest_ten_and_leaves_foreign_files_alone`。

---

## v2.23.120 — 2026-11-13

> 功能核查时发现的自启状态误判：从相对路径启动（`cd /d D:\software\myself` 然后
> `./QuickAchieve.exe`）时，设置页和诊断会把**已经生效**的自启报成"未生效"。

### 修复：路径归一化折叠 `.` / `..`

- 原因：`current_exe()` 在相对路径启动时会带回 `D:\software\myself\.\QuickAchieve.exe`，
  而计划任务里存的是 `D:\software\myself\QuickAchieve.exe`；`normalize_path()` 只做了
  斜杠/大小写归一，两个字符串不相等 → `task_points_here=false` → 状态误报。
- `normalize_path()` 现在先 `std::fs::canonicalize`（折叠 `.` / `..`，顺带解析短名），
  失败再退回原来的字符串归一。
- `exe_path()` 写入注册表 / 计划任务前也走 `abs_path()` —— 否则会把 `".\QuickAchieve.exe" --autostart`
  这种**相对命令**写进自启项，登录时工作目录不是 exe 目录，必然起不来。
- 新增单测 `normalize_path_collapses_dot_components`（`sub\..\q.exe`、`sub\.\..\q.exe` 与干净路径判等）。

### 验证

- `cargo test` 491 passed / 2 ignored；`cargo clippy --all-targets -- -D warnings` 干净。
- 真机：`cd /d/software/myself && ./QuickAchieve.exe --diag-probe` → 自启状态恢复为"已生效：计划任务"。

---

## v2.23.119 — 2026-11-13

> 用户上一轮的要求是「我就是要一个文件，不想要单独搞一个文件夹」。v2.23.118 已经把
> 持久数据收进 `%APPDATA%\QuickAchieve`，但里面还躺着 **75 MB 的 WebView2 缓存**。
> 这一版把这块也搬走了：**缓存放 `%TEMP%`，退出即删**，持久数据只剩配置 / 图标 / 日志（几 MB）+ 备份目录（你自己的数据）。

### 变更：WebView2 缓存放临时目录，退出即清

- 默认：`%TEMP%\QuickAchieve-WebView2-<pid>`，**退出时删掉**。
  目录名带 PID —— 新实例永远不会撞上旧实例的缓存，退出清理助手可以放心删；
  崩溃留下的残骸由**下次启动**统一清扫（`wv2: 清掉 N 个上次遗留的临时缓存目录`）。
- 退出清理分两步：
  1. 先直接删一次（大多数时候 WebView2 子进程已经退了）；
  2. 删不掉就把自己再拉起来一份 `--clean-webview <目录> --parent-pid <pid>` ——
     这个助手在**单实例检查之前**处理，只做一件事：等父进程（和
     `msedgewebview2.exe` 子进程）退出 → 删目录 → 静默退出；不建窗口、不读配置、不写日志。
- 想保留缓存（启动更快）：设环境变量 `QS_WEBVIEW_CACHE=persist`，就用
  `<数据目录>\WebView2`；想放别处用 `QS_WEBVIEW_CACHE_DIR=<目录>`。
- 之前在数据目录下的那份 `WebView2`（几十 MB）会在升级后第一次启动时自动删掉。

### 代价（如实说明）

- 每次启动缓存要重建，**第一个窗口慢 1~2 秒**；
- `localStorage` 不保留 —— 只有设置页搜索框的「最近用过」列表用它，其它设置都在
  `config.json` 里，不受影响；
- 运行期间 `%TEMP%` 下会有一个临时目录（退出即删）。**"运行中一个目录都不写"在
  WebView2 下做不到**，这是 Chromium 的机制，不是本程序的选择。

### 验证

真机（隔离实例）：
```
[15:00:00.051] === start, args=[…, --paused, --quit-probe], boot=no ===
[15:00:00.178] wv2: 清掉 1 个上次遗留的临时缓存目录
[15:00:02.051] quit-probe: 触发 quit_with_sync(0)
→ 退出后 %TEMP% 下已无 QuickAchieve-WebView2-* 目录
```
`QS_WEBVIEW_CACHE=persist` 也测过：不建临时目录、改用数据目录下的 WebView2。

---

## v2.23.118 — 2026-11-13

> 用户要求：「只想 QuickAchieve 只保留一个单 exe 文件，不会另外生成文件夹」。
> 现在 **exe 旁边就只有一个 exe** —— 配置 / 图标 / 日志 / 备份 / WebView2 缓存
> 全部收进 `%APPDATA%\QuickAchieve`；想要绿色便携，放一个 `portable.flag` 就切回去。

### 变更：默认单 EXE 模式（数据搬到 %APPDATA%）

- **存储策略**（`config::data_dir` 重写）：
  - 默认：`%APPDATA%\QuickAchieve`（配置 / 图标 / 日志 / WebView2 缓存），
    备份在其下的 `back`；
  - 便携：exe 旁边放一个空文件 `portable.flag` → 仍用 exe 同级的
    `Quick Achieve data` + `Quick Achieve back`（拷走文件夹就能换机）；
  - `QS_DATA_DIR` 显式指定 → 原样用它（测试 / 调试不变）。
- **老用户自动迁移**：exe 旁边已有 `Quick Achieve data\config.json` 时，第一次
  启动自动搬到 `%APPDATA%\QuickAchieve`。顺序是「先复制 → 逐项校验
  （config 大小 / 图标逐文件大小 / 备份逐文件大小）→ 全过才删旧目录」；
  任何一步不对就**继续用旧目录、数据一个字节都不动**，并在日志里说明原因。
- **WebView2 缓存也搬进数据目录**：通过 `wry::WebContext` 指定用户数据目录
  （`…\WebView2`），不再在 exe 旁边生成 `<exe>.WebView2`；旧的
  `<exe>.WebView2` 以及升级留下的 `*.old-*.WebView2` 会在启动时自动清理。
- **修掉一个潜在死锁**：老代码在"便携目录不可写"分支里直接 `win::log`，
  而 `win::log` 的开关判定会回头调 `data_dir()` —— 同一个 `OnceLock` 二次进入
  就是死锁。现在这类说明先攒进一个队列，启动日志落盘后再补写
  （`config::take_data_dir_notes`）。
- 备份目录跟着模式走：便携 → `Quick Achieve back`；单 EXE / 自定义 →
  `<数据目录>\back`。配置里若还留着"便携时代的备份路径"，单 EXE 模式下会被
  忽略，免得又把文件夹建回 exe 旁边。

### 文档

- README / README.en / HELP / HELP.en 的「数据放在哪」相关段落全部更新：
  默认 `%APPDATA%`、`portable.flag` 怎么开便携、升级时自动迁移、
  `WebView2` 缓存可以放心删（会自动重建）。
- 新增 2 条单测：迁移成功（复制 + 校验 + 删旧）与迁移失败（校验不过时源数据保留）。

**验证**：`cargo test`（490 通过 / 2 ignored）、`cargo clippy -D warnings`、
`node tools/check-all.js` 全绿；真机隔离目录实测：跑完一遍后**根目录只剩
`QuickAchieve.exe`**，`Quick Achieve data/back` 与 `<exe>.WebView2` 都被迁走/清掉，
`%APPDATA%\QuickAchieve` 下配置、图标、203 个备份、WebView2 缓存齐全，应用正常启动。

---

## v2.23.117 — 2026-11-13

> 用户报的核心问题：**设置里明明打开了「开机自动启动」，重启后却没有启动。**
> 顺着这条线还查出三处「看起来正常、实际在空转」的地方，一起修了。

### 修复：开机自启（整条链路重写）

**根因有三个，任何一个都足以让它失效：**

1. **启动自检被编译开关整段跳过**。旧代码在 `main` 里写的是
   `if cfg0.auto_start && … && !QS_LITE_PORTABLE { set_autostart(true) }`，
   而本仓库的构建正是 `QS_LITE_PORTABLE = true` —— 于是"注册表被优化软件删了 /
   被另一份副本顶掉 / 被任务管理器禁用"这些状态**永远没有代码去修**；
2. **写完不校验**。`RegSetValueExW` 返回成功就当真成功，组策略 / 安全软件 /
   注册表重定向让写入落空时，设置页照旧显示"开"；
3. **提权与 Run 项打架**。程序默认以管理员运行，而 `HKCU\...\Run` 只能拉起
   普通权限实例，起来之后还要 `ShellExecuteW("runas")` 二次提权 —— 开机那一刻
   这一跳可能被 UAC 拦住 / 被安全软件打断，表现就是"没自启"。

**现在的做法**（新增 `src/autostart.rs`，策略集中、win.rs 只留读写原语）：

- **两种落地方式，按要不要提权自动选**：
  - 需要提权 → **计划任务**（`ONLOGON` + `HIGHEST`），登录即以管理员启动，
    一次 UAC 都不弹；
  - 不需要提权 → `HKCU\...\Run`（不需要管理员，最轻）。
- 两条路都**写完立刻读回校验**（值真的写进去了、且指向**这一份** exe），
  结果如实回给界面；
- **每次启动自我修复一次**：要开却没生效 / 指向别处 / 被禁用 / 该用任务却只有
  Run 项 / 该用 Run 项却留着任务 → 重写；要关却还有残留 → 清掉；
  状态本来就对 → 只读一次，不写盘；
- 识别「任务管理器 → 启动」里被关掉（`StartupApproved\Run` 首字节 3），
  打开开关时顺手清掉那个停用标记；
- **绝不误删另一份副本的启动项**：清理残留时只清"指向自己"或"指向一个已经不存在
  的文件（僵尸项）"的项；带 `QS_INSTANCE_TAG` 的测试实例完全不碰别人的启动项。
  （自测时真踩到过：一份临时实例用默认配置启动，把正式版的 Run 项当"残留"删了 ——
  所以这条规则既写进代码，也写进了单测 `ensure_disable_keeps_another_copys_entry`。）
- **界面不再骗人**：开关下面那行显示真实状态（`已生效：计划任务 / 注册表启动项`
  或 `⚠ 没生效：原因`），并给「立即修复」和「在系统设置里查看」两个入口；
- **「一键诊断」新增四项**：配置/实际状态、注册表值原文、是否被系统禁用、
  计划任务在不在 —— 以后再遇到"没自启"，一份诊断就能定位；
- 自启命令带 `--autostart`：日志里能分清"开机拉起"和"用户双击"；
  提权重启时用原子量把这个事实带过去（不再改进程环境块）；
- 开机拉起时**先等 shell 就绪**（最多 10 秒）：登录那一刻 Explorer 还没把
  `Shell_TrayWnd` 建好，托盘图标会挂进虚空 —— 那也是"没启动"的一种。

### 修复：备份轮转每次保存都重解密全部旧备份

日志里能看到同一批 20 多份 `config.auto(...)` 被反反复复"已解开"：

- 轮转要给每份旧备份算完整度（= 解密 + 解析），而"比本次更有价值的备份不删"
  这条数据安全保护让份数长期高于上限，于是**每次保存**都要把整批重新解密；
- 更糟的是旧策略只保护、不封顶：每保存一次 +1 份、受保护的一份都不删，
  备份目录会**无限增长**（用户目录里已经攒了 20 多份两个月前的备份）。

修复：

- 完整度查询加**进程内缓存**（键 = 路径 + mtime + 大小 + 密码摘要），
  同一份文件一次会话只解密一次；
- 普通备份仍按 `MAX_ROLLING = 8` 轮转，受保护的另一本账，另有硬上限
  `MAX_ROLLING_HARD = 40`：超过就按时间删最旧的（含受保护的）并写日志 ——
  数据安全与"目录不会失控"两头都要。

### 修复：设置页每改一项就请求一次 GitHub 额度

`fillAbout()` 每次配置广播都会调 `refreshGithubRate()`，而配置广播很频繁
（拖一下收藏面板尺寸就是一次）—— 结果每改一个设置就往 GitHub 打一个
`/rate_limit`，日志里刷一串「update: 额度 …」，没网时还要等超时。

- 额度查询加 60 秒节流；用户主动操作（保存/清空令牌、检查更新）走
  `force = true` 立刻刷新；
- 额度那一行的精度要求本来就是分钟级。

### 改进：日志时间戳变成人话

旧日志每行是 `[SystemTime { intervals: 134390073465027177 }]` —— 用户发一份
日志过来，第一件事得先把这串 100ns 计数换算成时间（还是 1601 起点的 UTC）。
现在直接写本地时间：

```
[2026-11-13 10:10:24.456] === start, args=[…], boot=yes ===
```

`tools/` 里几个解析日志的脚本（verify-delay / select-bar-probe / r77-img-speed /
round33-diag / run-ocr-parallel-e2e）都已兼容新旧两种格式。

### 修复：`cargo test` 并行跑会偶发整进程崩溃

默认并行跑 485 条测试时，会随机得到 `STATUS_HEAP_CORRUPTION (0xC0000374)` ——
不是断言红，是测试进程直接崩掉：

- 根因：几类测试动的是**进程级共享资源** —— 剪贴板（全机器单例）、
  以及用 `std::env::set_var("QS_DATA_DIR"/"APPDATA")` 重定向数据目录。
  后者与别的线程里的 `env::var`（日志线程读数据目录就在读）是一对真实的
  数据竞争；
- 修复：`.cargo/config.toml` 加 `RUST_TEST_THREADS = "1"`，让本地的
  `cargo test` 与 CI（本来就带 `--test-threads=1`）行为一致；
- 顺手加固了"智能直达一次开门读全"那条测试：本机别的剪贴板监视器可能在我
  们写完的一瞬间改写内容，现在重试 3 次再判失败。

**验证**：`cargo test`（488 通过 / 2 ignored，14.8 秒）、`cargo clippy`、
`node tools/check-all.js`（UI 887 / 页面 56 / 命令表 / 英文 / 设置项全绿）、
真机隔离实例跑通 `--autostart` 启动路径（日志 `boot=yes`、等 shell、自检状态）。

---

## v2.23.116 — 2026-11-11

### 修复：托盘打不开设置 + 磨砂滑块拖动不生效

- 托盘双击/菜单并发建设置窗会以 WebView2 `0x80010108` 失败：新增建窗互斥
  `SETTINGS_BUILDING`，失败 250ms 自动重试最多 2 次；菜单统一走
  `tray_open_settings()`；补 `tray: 打开设置` 与重试日志；
- 磨砂强度 `barBlur` / 底板透明度 `barBgAlpha` 改为 `input` 时 120ms 防抖落库，
  拖动中横条就跟着变；`change` 再补一次保证最终值；
- 真机验证：input-only 改 blur/alpha，配置与横条 CSS 同时更新。

---

## v2.23.115 — 2026-11-10

### 后台任务统一调度：tasks.rs 工作池 + 定时线程

- 新增 `src/tasks.rs`：2 条工作线程 + 1 条定时线程，panic 隔离；
- 锁屏/更新/设置/OCR/QR/图标编辑等窗口就绪前的 show/focus 改为
  `spawn_later`，不再每次起一条线程；
- `__probe_bg_show` 后台弹条探针走工作池；
- 阻塞型任务仍走专用线程，不塞 2 人池；
- 新增 2 条单测，Rust 测试 476 → **478** 全过。

---

## v2.23.114 — 2026-11-10

### 面板搜索：数据级过滤，只建命中格

- 过滤时不再全建 260 格再按 DOM 隐藏，而是每个 filler 只建命中行；
  没命中的 grid 标 filled+hidden，不建任何格子；
- 过滤词变化自动重算 `renderList`；清空时同步恢复完整 DOM（面板隐藏时无感）；
- 非搜索态滚动懒建逻辑不变；
- UI 887 / 页面 56 / E2E 4 场景全绿。

---

## v2.23.113 — 2026-11-10

### main.rs 第十一刀：apply_view 拆出

- 整份配置恢复/导入 `apply_view`（542 行）搬到 `settings_apply.rs`；
- 相关 main 函数改 `pub(crate)`（broadcast / config_view / copy_diagnostics /
  merge_restored_custom_engines / parse_hotkey / refresh_steal_hotkeys 等）；
- 命令表检查正则支持 `pub(crate) fn`（`copy_diagnostics` 仍是命令）；
- `main.rs` 24,448 → **23,907** 行（累计 −2,200）。

---

## v2.23.112 — 2026-11-10

### main.rs 第十刀：apply_one_setting 拆出

- 单键写入核心 `apply_one_setting`（467 行）搬到 `src/settings_apply.rs`；
- 只改内存配置，不落盘/不广播；`set_setting` / `set_settings` 命令壳仍留 main；
- `app` / 启动密码哈希 / 开机启动偏好 / 区域动作归一化改 `pub(crate)`；
- `main.rs` 24,908 → **24,448** 行（累计 −1,659）。

---

## v2.23.111 — 2026-11-10

### main.rs 第九刀：设置页配置视图拆出

- `config_view_of`（269 行）+ `ocr_creds_view` / `trans_creds_view` 搬到
  `src/settings_view.rs`；
- main 只留 `config_view` / `defaults_view` 命令壳；写入链路下一刀；
- `tools/check-settings.js` 改读 `settings_view.rs`，恢复 77 控件 / 18 滑块 /
  134 key 全对；
- `main.rs` 25,203 → **24,908** 行。

---

## v2.23.110 — 2026-11-10

### main.rs 第八刀：网格配置读取 + setter 拆出

- `grid_config` / `set_grid_size` / `set_grid_behavior` / `set_grid_items`
  的实现搬到 `grid_cmds.rs`；
- 模块只读/改 Config，main 命令壳负责锁、保存、广播、日志；
- 网格命令组只剩 `set_grid_hotkey`（钩子键位与收藏夹冲突检查）留 main；
- `main.rs` 25,280 → **25,203** 行。

---

## v2.23.109 — 2026-11-10

### main.rs 第七刀：grid 页管理命令拆出

- `grid_page_add/rename/delete/set_default`、`grid_app_page_set/remove`
  的实现搬到 `src/grid_cmds.rs`，只改 Config，不落盘/不广播/不写日志；
- main 保留命令壳，负责锁、`config::save`、`broadcast`、日志；
- 新增 2 条单测，Rust 测试 474 → **476** 全过；
- `main.rs` 25,338 → **25,280** 行。

---

## v2.23.108 — 2026-11-10

### settings.js 第四刀：剪贴板历史拆出

- 剪贴板历史（`paintClipHist` / `loadClipHist` / `saveClipHist` /
  `bindClipHist` / `clipHistCfg`）搬到 `ui/settings-cliphist.js`（99 行）；
- settings.js 12,615 → **12,536** 行（累计 −433）；
- 隐私口径不变：只存本机、不同步、可清空。

---

## v2.23.107 — 2026-11-10

### settings.js 第三刀：搜索运行时拆出

- `bindSettingsSearch`（184 行）+ `findIndex`/`findCursor`/`findClose`/`findReveal`
  搬到 `ui/settings-search.js`；
- 依赖用对象传入（`$` / `gotoPane` / `invoke` / `pyInitialsOf`）；
- settings.js 12,822 → **12,615** 行；搜索模块 76 → 279；
- 测试保持全局 `bindSettingsSearch()` / `findReveal()` 调用点不变。

---

## v2.23.106 — 2026-11-10

### bar.js 第四刀：renderPanel 整体拆出

- 262 行的 `renderPanel` 搬到 `ui/bar-panel-lazy.js`；
- 面板状态仍留 bar.js，桥新增 `getConf` / `panelGroupFilter` /
  `panelRenderSig`/`setPanelRenderSig` / `panelRenderOwner`/`setPanelRenderOwner` /
  `panelScrollBound`/`setPanelScrollBound` / `setFavFromEngines` /
  `inputEngFilter` / `QS_FAV_PREFIX` / `setPanelFav`；
- `bar.js` 6,997 → **6,765** 行；lazy 243 → 489；
- UI 887 / 页面 56 / E2E 4 场景全绿。

---

## v2.23.105 — 2026-11-10

### bar.js 第三刀：平铺区渲染拆出

- `renderFlatBody` + `panelSubMeta` 搬到 `ui/bar-panel-lazy.js`；
- `QSBar` 桥补 `setPanelFillers` / `PANEL_SUBS` / `PANEL_SUB_FALLBACK` /
  `PANEL_GROUP_FALLBACK` / `panelSubFilter` / `panelCatFilter`；
- `bar.js` 7,071 → **6,997** 行；lazy 161 → 243；
- E2E 4/4 场景、31/31 断言全过（移远本轮也 5/5）。

---

## v2.23.104 — 2026-11-10

### E2E 静态检查进 CI + 七项验收文档

- CI 与 release.ps1 增加 `node --check tools/e2e/*.js` + `run.js --list`，
  场景文件写坏或登记漏了会立刻红（真机运行仍需桌面会话）；
- 新增 `docs/ACCEPTANCE-2026-11-10.md`：七项逐条证据与前后指标；
- 本版无产品行为改动。

---

## v2.23.103 — 2026-11-10

### bar.js 第二刀：最近使用一栏拆出

- `renderRecentSection`（约 60 行）搬到 `ui/bar-panel-lazy.js`；
- `bar.js` 7,128 → **7,071** 行；`QSBar` 桥补 `barList` / `panelTree` / `barT`；
- 「最近使用」仍排除横条上已固定的引擎、最多 20 颗、保留 `data-filled` 账目。

---

## v2.23.102 — 2026-11-10

### E2E 第四个场景：设置页搜索

- 新增 `tools/e2e/settings-search.js`：搜索框、结果列表、点结果跳分页、
  动作可搜、Esc 收起，共 9 条断言；
- E2E 合计 4 场景 / 31 断言；
- `away` 场景在指针被外部移动时整场 skip，不再把环境干扰报成产品失败；
- README 补 search 场景与端口示例。

---

## v2.23.101 — 2026-11-10

### 前端拆分第三刀：settings-search.js

- 设置页搜索的索引构建（`findPaneName`、`FIND_ACTIONS`、`findActionEntries`、
  `buildIndex`）搬到 `ui/settings-search.js`（76 行）；
- `settings.js` 12,884 → **12,822** 行；`findBuildIndex` 变 5 行包装器，
  `pyInitialsOf` 由调用方传入；
- 搜索绑定/上下键/跳转高亮/动作执行仍留 settings.js。

---

## v2.23.100 — 2026-11-10

### 前端拆分第二刀：settings-card-reset.js

- 「恢复本节默认」按钮的安装/点击逻辑搬到 `ui/settings-card-reset.js`（88 行）；
- `settings.js` 12,969 → **12,884** 行，只留 10 行包装器；
- 依赖用对象显式传入（`getConf` / `getDefaults` / `setDefaults` / `invoke` /
  `toast` / `SLIDERS`），不依赖跨脚本顶层变量；settings.html 与测试加载顺序同步；
- E2E「恢复本节默认」6 条断言全过。

---

## v2.23.99 — 2026-11-10

### 前端拆分第一刀：bar-panel-lazy.js

- 引擎面板懒建/分片填充（`panelFillOne`、`panelFillAllChunked`、`panelWatch`、
  `schedulePanelPush`）搬到 `ui/bar-panel-lazy.js`（99 行）；
- `bar.js` 7,229 → **7,128** 行；
- 新增 `window.QSBar` 依赖桥（getter），解决 jsdom 逐脚本 eval 时顶层
  `let/const` 不共享的问题；index.html 与测试加载顺序同步调整；
- UI 887 / 页面 56 / E2E 3/3 全绿。

---

## v2.23.98 — 2026-11-10

### 拆分 main.rs 第六刀：capture_env 补前台/终端判断

- `foreground_still_target` / `foreground_is_self_any` / `is_console_window`
  搬进 `src/capture_env.rs`（162 行）；
- `main.rs` 25,397 → **25,338** 行（六刀累计 -769）。

---

## v2.23.97 — 2026-11-10

### 拆分 main.rs 第五刀：capture_env.rs

- 剪贴板 owner 是否可信、`clipboard_owned_by`、微信进程判断、`same_app_pid`
  搬到 `src/capture_env.rs`（99 行）；
- `main.rs` 25,490 → **25,397** 行（五刀累计 -710）；
- `is_wechat_exe_name` 的单测跟着改 import，其它调用点不变。

---

## v2.23.96 — 2026-11-10

### 拆分 main.rs 第四刀：text_ops 补齐智能换行

- `unwrap_lines` / `ends_sentence` / `ends_punct` / `is_structural_line` /
  `needs_space_between` 搬进 `src/text_ops.rs`；
- `main.rs` 25,591 → **25,490** 行（四刀累计 -617）；text_ops 342 行；
- 命令壳、剪贴板备份还原、回写目标软件仍留 main。

---

## v2.23.95 — 2026-11-10

### 拆分 main.rs 第三刀：text_ops.rs + clippy 闸门修复

- 包裹符号与文本处理的纯函数（`WRAP_PAIRS`、wrap 核心、智能去空格/标点全半角/
  标题/句首大写）搬到 `src/text_ops.rs`（243 行）；
- `main.rs` 25,824 → **25,591** 行（三刀累计 -516）；
- 修掉 CI 里原本就红的 clippy 问题：clip.rs 孤立 doc、config.rs `#[test]`
  错位、两处多余借用、拆分后的多余 import；`-D warnings` 全绿。

---

## v2.23.94 — 2026-11-10

### 拆分 main.rs 第二刀：ocr_plan.rs

- OCR 的「跑哪几家 / 缺凭据时补本地 / 凭据判断 / 默认在线引擎」四个纯函数
  搬到 `src/ocr_plan.rs`（128 行），main 用别名导入，调用点和单测不变；
- `ocr_forced_engines` / `ocr_creds` 改 `pub(crate)`，静态与字段映射仍留 main；
- `main.rs` 25,985 → **25,824** 行（两刀累计 -283）。

---

## v2.23.93 — 2026-11-10

### housekeeping 线程合并

- `binwatch`（20s）与设置窗回收（5s）合并成一条 `qs-house`，按最近到期时间
  唤醒；少一条常驻线程，设置窗回收关闭时不再空转；
- 静态闸门抓到 `ocr_start_flow` 里同步建设置窗：合并进已有的后台线程，
  建窗明确脱离命令栈，少一条一次性线程；
- binwatch 的 45s 首延时、20s 间隔、忙时不交班逻辑不变。

---

## v2.23.92 — 2026-11-10

### 拆分 main.rs 第一刀：clip_open.rs

- 「智能直达」业务（约 110 行）+ `is_open_failure` + 单测搬到
  `src/clip_open.rs`；`main.rs` 只留 4 行命令壳，少约 130 行；
- 依赖面只有 `clip/paths/engines/open` + 日志，行为零变化；
- 确立「命令壳留 main、业务进模块」的拆分样板，后续 capture/bar/grid 照此推进。

---

## v2.23.91 — 2026-11-10

### 右键兜底并入移远循环，再少一条高频线程

- `qs-rbtn`（20ms 轮询）并入 `qs-baraway`（70ms）：少一条常驻线程，
  横条显示时定时唤醒从 50+14 次/秒降到 14 次/秒；
- 右键主路（低级鼠标钩子）不变，兜底延迟上限 20→70ms；
- 删掉 `RBTN_PARK` 条件变量、唤醒函数和 `layout_bar` 里的空唤醒块。

---

## v2.23.90 — 2026-11-10

### 引擎图标转 WebP，exe 瘦身

- 220 个被引用的 PNG/ICO 图标转**无损 WebP**：图标目录 2.6 → 0.82 MB，
  UI 资源 5.17 → 3.46 MB，嵌入压缩 2.10 → 1.54 MB，exe 8.20 → 7.26 MB；
- 修掉 3 个历史坏图标（2 个假 PNG 回退字母徽标、1 个 WebP 错用 .png）；
- E2E 增加「面板 242 张图 0 张坏图」断言；指针定位改为回读确认，
  确认不了就 SKIP，不再把环境问题当产品失败。

---

## v2.23.89 — 2026-11-10

### 少一个常驻线程 + 设置项全量对账 + E2E

- 置顶守护（每 800ms）并入「移远收起」循环：横条藏着时零系统调用，
  少一条常驻线程；
- 设置项检查扩到全部 77 个控件：新增 `tools/settings-schema.json` 登记
  8 个别名 + 15 个本地/专用命令控件，作为前端第 5 项自检；
- `tools/e2e/` 真机 E2E 进仓库（移远/磨砂/恢复默认，19 条断言），
  静止场景遇外部指针移动会 SKIP 并重开，不误报。

---

## v2.23.88 — 2026-11-10

### 设置默认值单一来源 + 每节恢复默认

- 新增 `defaults_view()`：默认值由 Rust `Config::default()` 出，不再让
  设置页维护第二份；
- 每张设置卡片的标题右侧多一颗「恢复本节默认」：只处理数字/开关，
  不碰路径、凭据、数组；只提交改过的字段；
- 磨砂这一节恢复的是磨砂样式默认强度 12（不是全局默认的 0）；
- 懒加载默认值，启动时序不影响按钮安装；
- 修复 i18n 生成器覆盖手工改稿的漂移，补「恢复本节默认」英文；
- 英文覆盖允许残留 3→5，写明是引擎名/语言自称这类用户数据。

---

## v2.23.87 — 2026-11-09

### 「鼠标移远就收起」再修

- 指针**没动过**就不算移远：横条弹出时记录指针位置，累计移动 ≥6px 才
  开始按距离判断 —— 修复多行划词时「横条挂在选区下方、指针停在选区中间，
  弹出 1 秒后自己消失」；
- 真正移开后 0.35 秒收起（原 0.6 秒偏慢）；中途回来重新计时；
- 新增诊断日志 `bar-away: 指针移动 ≥6px —— 开始判距离`；
- 设置页文案同步为「约 0.3 秒后收起」。

---

## v2.23.86 — 2026-11-09

### 修复「鼠标移远就收起」不生效

- 距离基准从**窗口外框**改成**可见横条**：外框四周有 48px 透明留白，
  阈值 40px 时实际要离开胶囊约 88px 才触发，看起来像没生效；
- 面板展开时距离基准包含面板，指针在面板里不算走开；
- 日志仍会写「开始计时 / 连续 Xms / 收起」，方便确认。

---

## v2.23.85 — 2026-11-09

### 磨砂改为静态雾面（省 GPU）

- 磨砂不再抓屏 / 不再跑 WebGL / 不再逐帧重绘：改成半透明底板 +
  白色雾面 + 静态细颗粒，背后内容直接透出、滚动自然跟随；
- 「磨砂强度」= 雾面浓度，「底板透明度」= 100 完全透出 / 0 实色；
- 拖动立即生效，不再需要画布重绘；
- 液态玻璃样式保持原样（可选 WebGL，仅主动选择时才跑）；
- 修复 0 被当成默认 55 的小问题。

---

## v2.23.84 — 2026-11-09

### 真磨砂

- 磨砂样式改为**抓屏 + WebGL 着色器模糊**：CSS backdrop-filter 在透明
  悬浮窗里糊不到桌面，所以以前「磨砂强度」调了没区别；
- 磨砂模式只保留模糊（折射/色差/倒角/高光归零），0–32 每一档都有明显差别；
- 模糊核改黄金角螺旋 20-tap，画面平滑不噪；
- 修复画布在配置变化时不重绘：拖磨砂强度 / 底板透明度即时生效；
- 「底板透明度」语义统一：100 = 纯磨砂背景，0 = 实色底板；磨砂层始终
  不透明地替掉桌面，不会露出清晰内容；WebGL2 不可用时退回实色。

---

## v2.23.83 — 2026-11-09

### 磨砂 → 透明磨砂

- 磨砂样式下横条底板默认半透明（55%），背后能透出来；
- 新增「底板透明度」滑块（0–100）：只改横条底板（非图标部分），
  图标浓淡仍由「横条不透明度」控制；
- 100 = 实色老观感，0 = 完全透明只剩图标；
- 面板 / 右键菜单保持实色可读；默认与液态玻璃样式不受影响；
- 设置页磨砂预览同步显示透明底板。

---

## v2.23.82 — 2026-11-09

### 横条自动收起

- 指针**在横条上移动**现在会重置「无操作计时」（v2.23.79 误伤：在横条上
  找按钮 5 秒没点就被收走）；
- 「鼠标移远就收起」更快：越过阈值后 0.6 秒收起（原 0.9 秒），首屏宽限
  0.4 秒（原 0.6 秒）；
- 新增「开始计时 / 实际距离 / 阈值」日志，排查"为什么没收"有迹可循；
- 设置页文案改成与实现一致：指针离**横条**、约半秒后收起。

---

## v2.23.81 — 2026-11-09

### 改名：智能直达

- 网格页那一格从「最近剪贴板」正式改名 **「智能直达」**（格子 / 选板 /
  设置说明统一）。

### Ctrl+C 交还系统

- 移除 v2.23.77 的「复制链接后弹直达条」（钩子分支 / 后台读取 / 配置项 /
  设置开关 / 导出项全部删除）；按 Ctrl+C 不再读剪贴板、不再弹条；
- 取词时用户还按着 Ctrl / Alt / Win 就不再注入模拟 Ctrl+C；
- 终端类窗口依旧绝不发 Ctrl+C。

### 智能直达更稳

- 一次开剪贴板同时读文件 + 文本（原来两次开门，中间可能读到空）；
- 重试窗口加长到约 250ms，并补读一次；
- 打开失败（没关联程序 / 路径不存在 / 网址启动失败 / 剪贴板被占）
  明确提示，不再静默当成成功。

---

## v2.23.80 — 2026-11-09

### 网格页：智能直达 · 最近剪贴板

- 「添加到这一格」的智能直达分组常驻，新增「最近剪贴板」格子；
- 点击后按剪贴板里最新一条记录的类型打开：网址 → 浏览器、文件夹 →
  资源管理器、文件 → 默认程序；
- 支持资源管理器 Ctrl+C 复制的文件 / 文件夹（CF_HDROP）；
- 不是文件 / 文件夹 / 网址时提示「不是 文件、文件夹、网址，无法打开」，
  网格保持展开。

### 修复：翻译移出横条后重启复活

- 新增 `trans_add_to_bar` 记录用户是否要翻译按钮；
- 启动迁移不再无条件补回 `@trans`；
- 老配置一次性推断「用户早就移出过」，升级后不会被偷偷加回。

---

## v2.23.79 — 2026-11-08

### 横条自动收起修复

- `pointermove` 不再重置「无操作收起」计时，只有点击 / 滚轮 / 按键才算操作；
- 指针停在横条上但不点击：5 秒后再等 1.2 秒即收起，不再无限续期；
- 鼠标移远连续确认时间从 1.8 秒缩短到 0.9 秒，移远后更快消失；
- 面板 / 菜单打开时仍不自动收起，取词补字和拖拽期间继续暂停判断。

---

## v2.23.78 — 2026-11-08

### 设置页横条成员统一

- 去掉「收藏这段文字」在成员列表上方的独立提示块；
- 未加入横条时改成和 OCR / 识图 / 翻译 / 万能框选同款的
  「＋ 加进横条」入口行；
- 加入后照常作为普通成员行，可拖动、换图标、移出；
- `@favquick` 纳入内置功能哨兵与 `qsFuncIcon`，统一显示星标。

---

## v2.23.77 — 2026-11-08

### 复制链接 → 直达条

- 新增「复制链接后弹直达条」（默认开，可在 通用 → 触发 关闭）：
  只有剪贴板新内容确实是网址时才弹，普通文字/图片复制不打扰；
- 抖音短链 `https://v.douyin.com/…` 与分享文案中的链接均可识别；
- 「打开直达链接」按钮改为内联 SVG + 强调色，不再受 emoji 字体影响；
- 前端增加 http(s) 兜底，迟到补字会复位 OCR-only 形态；
- 帮助/README 中过期的「Ctrl+C 取词」说明同步为「复制链接直达」。

---

## v2.23.76 — 2026-11-08

### 划词 / 横条

- 修复“剪贴板里已有同一段文字时，取词成功却被判成没选中”的误判；
- 修复微信进程名判断永远失败，导致微信专属复制预算与延迟还原失效；
- 补字线程增加终端保护与前台复核，避免误发 Ctrl+C / 复制错窗口；
- 取词在途计数改为原子计数，补字期间不再被“鼠标移远”提前收条；
- 先弹的空条会等 layout 完成再补字，用户按 Esc 则正确作废；
- 不再把 Chromium 整块渲染区当文字表面，拖滚动条/图片不再冒空条；
- 三击选段去重、双击间隔改读系统设置、黑名单按按下位置判定。

### 托盘 / 退出

- 锁屏退出、更新重启、托盘退出统一清理临时图与托盘图标；
- NIM_DELETE 重试，TaskbarCreated 后自动重挂图标；
- 退出 watchdog 不再砍断 WebDAV 退出同步。

### 配置 / 备份 / 导出

- 自定义备份目录增加 sidecar，主配置解不开时仍能自动找回；
- 显式恢复/导入可解除锁写，backup.key 原子写；
- 恢复前快照按修改时间裁剪；
- 云端“仅保留 N 份”先过滤本软件备份再算名额；
- 导出表补齐网格、OCR、翻译、外部软件、AI 抠图；
- @favquick 与主题迁移改为一次性，移出/跟随系统不再被启动改回；
- 图标编辑器 JPEG/SVG 扩展名修正。

---

## v2.23.13 — 2026-11-02

### async 命令不再占着主线程（翻译 / 重新识别期间界面不冻）

注册命令时，`async` 这个信息**在注册那一刻就丢了** —— 运行时只知道"有这么个 command"，
于是 13 个 async 命令（`trans_run` / `ocr_rerun` / `ocr_rescan` / `trans_test` /
`icon_remove_bg` / `update_install` / 各个 `open_*` 帮助页…）照样在主线程上
`block_on(未来)` 跑完。

后果：点「重新识别」或翻译一段长文，**整个界面冻结 25~90 秒**，连"正在识别…"
都刷不出来；翻译的流式增量（`qs://trans-chunk`）全堵在事件队列里，翻完才一起涌出 ——
"第一个字几百毫秒"的设计等于没有。

修法：宏在注册时多带一个 `is_async` 字段，`run_ipc` 看到 async 就把命令丢到工作线程，
主线程立刻返回；结果通过 `eval_in` 投递回来（那条路本来就能跨线程）。

---

## v2.23.12 — 2026-11-02

v2.23.11 的收尾补丁，四件小事，都是"不出事就没感觉、出事就很难查"的那种。

- **退出兜底**：退出时同步挪到后台线程之后，万一那个线程自己卡住（网络栈卡死不是没可能），
  现在 8 秒后强制退出 —— 绝不让"点了退出却永远退不掉"发生。
- **托盘图标句柄不再泄漏**：`install` 重复调用时会把旧 HICON 销毁（`set_icon` 一直有，
  这里以前漏了）。
- **"托盘没装上"现在能被发现**：`install` 以前恒返回 `true`，于是 `Shell_NotifyIconW`
  失败（资源管理器正在重启时很常见）在日志里完全看不出来，`refresh_tray` 还会以为托盘在。

---

## v2.23.11 — 2026-11-02

> 这一版把上一轮审计里"知道但没动"的那一批清掉了 —— 全是**窗口生命周期**上的坑。

### 一、编程式关窗不跑清场逻辑（会话串台）

`WebviewWindow::close()` 原来就是 `destroy()`：**同步**摘 label、然后投递拆窗，
`on_window_event` 里挂的 `CloseRequested` / `Destroyed` **一次都不会触发**。
于是结果窗 / 翻译窗 / 图标编辑器的"关窗即清场"只在**用户点 X** 时生效，
后端主动关窗全靠各调用点手写补偿（`close_ocr_window` 里那句 `clear_ocr_session()`
就是补丁）—— 漏一处，下一轮就带着上一轮的状态。

现在 `close()` 先派发 `CloseRequested` + `Destroyed` 再拆窗
（程序主动关 = 一定要关，所以不理会 `prevent_close`，那只约束用户点 X 那条路）。

### 二、用户关掉的结果窗会自己弹回来

多引擎并行时第二家还在跑，用户先把结果窗关了；那一路回来之后仍然会
`open_ocr_window` → **窗口自己又冒出来**。

现在记两个时间戳：这一轮识别什么时候开跑（`OCR_FLOW_EPOCH`）、
用户最后一次关窗是什么时候（`OCR_CLOSE_EPOCH`）。"关窗晚于开跑且还在 5 秒内"
就跳过重建；用户重新发起识别会刷新 FLOW_EPOCH，立刻恢复。

### 三、全屏遮罩可能连开两个

外面那道重入闸门是 RAII 的，**函数一返回就放开了** —— 而窗口要等主线程跑
闭包才建。这段空窗期里连按热键 / 热键+托盘同时触发，两次都能过检查：
`WINS.insert` 会**静默销毁前一个原生窗口**，用户看到遮罩闪一下重建、正在拖的框作废。

现在闸门挪进真正 build 的那段闭包里抢（RAII 兜底，panic 也会复位），
外面只做一次廉价的"已经在开就别排队"。

### 四、点「退出」卡 6 秒

开了「退出时同步」的话，托盘菜单回调（本身就在主线程）里 `recv_timeout(6s)` ——
菜单消失了、整个程序僵住不重绘，用户以为没点上，接着再点。

现在同步在后台线程跑，跑完（或超时）由它自己 `exit`，主线程立刻返回。

### 五、退出后托盘留僵尸图标

进程没了、图标还挂在通知区，要等鼠标划过才消失。现在退出路径会 `NIM_DELETE`
并销毁图标句柄。

### 六、窗口监听器越积越多

用户点 X 关窗那条路径清了 labels/states，**没清 handlers** ——
同名窗口下次重建会把旧 handler 一起挂上：事件触发两次、三次，越用越多，
里面若捕获了旧窗口对象还会对着已销毁的窗口操作。现在一并清掉。

---

## v2.23.10 — 2026-11-02

### 一、新版装好了却不生效 → 现在自动接管

**这次排查最大的教训**：用户机器上的程序是**管理员权限**在跑，普通权限杀不掉；
而换新版的做法是"旧 exe 改名、新 exe 拷回原路径"，进程本身还在跑旧代码。
结果：我这边修好、测试全绿、发版、部署，**他那边一直跑着 13:35 启动的旧版本**
（部署的 2.23.9 是 16:52 的事）—— 他报的问题我这边怎么都复现不了，白折腾几轮。

现在：程序每 20 秒看一眼**磁盘上 exe 的文件版本**，和自己的版本号对不上就在
**空闲时**自动交班重启（带 `QS_TAKEOVER=1`，新进程会等单实例互斥体让出来）。
横条开着、框选遮罩在、拾取器在，都算"忙"，绝不打断用户。

实现要点：
- 版本比较用 `GetFileVersionInfoW` 读磁盘 exe 的 `VS_FIXEDFILEINFO`，和自己的
  `CARGO_PKG_VERSION` 比；
- 只比 主.次.修订 三段，不比 build；
- 启动后等 45 秒再开始盯（避开建窗/装钩子那段），之后每 20 秒一次。

### 二、穿透浮层会让"选中文字"整条链路失败

用户日志里发现：拖选落点常常是一个第三方工具窗
（`HwndWrapper[MouseWheelEnhancement.App…]`），我们拿它的 pid 当"选词目标" →
和前台浏览器对不上 → `capture_selection_fast` 判"前台已经换人"、**连 Ctrl+C 都不发**
→ 浏览器里选了一整段却什么都不弹，且日志里看不出原因。

修法：新增 `window_under_point_app()` —— 鼠标底下的窗口如果是
**点击穿透（`WS_EX_TRANSPARENT`）/ 分层工具窗（`WS_EX_LAYERED|WS_EX_TOOLWINDOW`）/
纯工具窗（`WS_EX_TOOLWINDOW`）**，就当它是盖在上面的浮层，改用**前台窗口**
来认"这次选词属于谁"。`window_under_point()` 本身语义不变（别处还需要"真实是谁"）。

顺带堵一个危险口子：终端判据以前只看鼠标底下那个窗口；浮层盖在终端上时，
我们会把 Ctrl+C 发到**下面的终端**里 —— 那是中断信号，会把用户正在跑的编译/脚本杀掉。
现在把"鼠标底下的窗口"和"用户以为在操作的那个窗口"都查一遍。

还有：`capture(exact): 前台已经换人` 这条日志现在带上两边的 exe 名，
下次能一眼分清"真的是两个软件"还是"同一个软件的不同进程"。

### 三、自建 Tauri 兼容层的三个硬伤（全盘审计发现）

**① 7 个「选文件 / 选目录」命令把主线程堵死 2~5 分钟（其中一个永久冻死）**

`run_on_main_thread` 原来**只投递、从不内联**。而命令本身就在主线程的
`drain_ipc → run_ipc` 调用栈里同步跑 —— "投递一个弹框任务、然后自己阻塞等结果"
就成了**自己等自己**：对话框永远轮不到，界面完全不重绘。

命中：`pick_app`(300s) / `ai_model_dir_pick` / `ai_cutout_pick` / `ai_cutout_save` /
`icon_editor_export` / `shortcut_pick_icon` / `pick_backup_dir`(120~180s)、
**`fav_pick_image`（无超时，永久冻死）**。

修：`run_on_main_thread` 在主线程上**当场执行**（恢复 Tauri 语义）；
`fav_pick_image` 的无超时 `recv()` 也换成 120s 超时兜底。

**② `async` 命令的等待是 100% 单核忙等**

`JoinHandle::poll` 拿不到结果就 `wake_by_ref()` 立刻自唤醒 —— `pollster::block_on`
马上重 poll，一轮空转就是一次 `try_recv`。翻译 / 重新识别期间**一个核满载**。
修：改成"睡 5ms 再看"，CPU 降到接近 0（延迟对网络类任务无感）。

**③ 全屏框选遮罩的 Win32 强杀兜底是死代码**

`hard_close_region` 用 `get_webview_window("region").is_none()` 判"关掉了没有"，
而 `close_window()` 会**同步**摘 label → 第一次查就 `gone = true` → 永远走不到
`force_kill_overlay`。后果：主线程卡住时按 Esc / 30 秒总闸，日志写"已关闭"，
**遮罩还在屏幕上吃鼠标**，用户满屏点不动只能杀进程。
修：判据换成 `REGION_HWND` 的 `IsWindow`（原生窗口还在不在）。

**④ 主线程 panic 现在会写进 log.txt**
以前 panic hook 只写 `trace`（默认不落盘），主线程一 panic 的表现就是"程序突然没了"、
日志一片空白。现在同时走 `win::log` + `log_sync`。

### 四、帮助页 / 文档全部对齐实现（共 25 处）

审计逐条核对了设置页帮助、英文帮助、README、`docs/HELP.md` 与代码现状，修掉：

- **托盘右键菜单 4 项全写错**（实际是 设置… / 暂停使用 / 截图识别文字 / 立即同步到云端 / 打开配置目录 / 退出）；
- **「结果窗固定在默认引擎」说明反了**：r78 起同时识别多家一律并排多框，这个开关只管"只跑一家"；
- **导出说明整节过期**：`.qsconf` 现在支持「加密导出」，勾到隐私项会**强制加密并锁死**，加密文件导入时要密码；
- **Ctrl+C 的开关名对不上**：那颗开关原标签是「按快捷键弹出网格页」，实际只管 Ctrl+C 取词 —— 已改名「复制时弹横条（Ctrl+C）」；
- **删掉不存在的功能说明**：「按住空格拖动可以挪动横条」（代码里没有这个功能）；
- **4 处导航路径**（应用范围/横条样式/预览/快捷键独占）跟着 2026-10-23 的拆栏改正；
- **引擎数 780+ → 777**、**识图"三家填图片地址" → 两家**、**附加功能 8 项 → 10 项**、
  **添加内容"分三块" → 8 组平铺**、**在线引擎名**（阿里云百炼 → 通义千问）等；
- **关于页数据目录**：不再一律写 `%APPDATA%`，改成"便携优先，写不进去才退回"。

### 五、设置页 ↔ 后端：两处"开了却没生效"

| 问题 | 现象 | 修法 |
|---|---|---|
| **「默认以管理员身份运行」显示开、实际不提权** | 便携构建把 fallback 钉死成 false，而界面显示的是配置默认值 true → 全新安装勾着却以普通权限跑；微信/QQ 是管理员权限，UIPI 让全局钩子收不到它的输入 → **微信里划词不弹条、快捷键不灵** | 首次启动按配置默认值决定并**立刻写进 `elevate.pref`**，让"显示的状态"和"真实行为"从此一致 |
| **「没取到文字就不弹」默认值三处打架** | `Config::default()`=关 / serde=`开` / 前端=`开` → 全新配置弹空横条、老配置不弹 | 统一成 **开**（与帮助文字、serde、前端一致） |

顺带修：

- **恢复备份后界面语言不回来**：`config_view` 一直广播 `uiLang`，`apply_view` 漏了这一项；
- **横条少一颗识图入口**：`bar.js` 里判断 `imgEnable` 用的是 `!!CONF.x`（缺省=关），
  同函数别处都是 `!== false` —— 配置还没送到时那颗 🖼 会消失；
- **两个开关的缺省显示**：`SWITCH_DEFAULT` 补上 `notifyFeature` / `hotkeyExclusive`（默认都是开）。

---

## v2.23.9 — 2026-11-02

### 单击 / 双击也会弹横条：UIA 把"光标"读成了"1 个字符的选区"

用户报：「双击也会出现横条，哪怕没选中文字……横条只会以设置里面规定的两种方式出现」。

**没有猜，去看了他机器上的 log.txt**，一眼看到：

```
uia: 读到选区（耗时 4ms）
start_capture: UIA 通道拿到 1 chars      ← 只拿到 1 个字符
mouseup: drag=false (move=false moved_far=false) at=(2236,804)   ← 就是一次单击
```

根因：Chromium 系（`Chrome_RenderWidgetHostHWND`）在**只有光标、没有任何选区**时，
`GetSelection()` 仍然返回一个"落在光标处"的范围，而 `GetText()` 会把它读成
**1 个字符**。我们一看"有字"就当成了选区 → 每次单击都弹，双击只是按了两次。

**修法**：判断这个范围是不是**折叠**的（起止是同一个端点）。

```rust
r.CompareEndpoints(TextPatternRangeEndpoint_End, &r, TextPatternRangeEndpoint_Start)
// == 0 → 只有光标，不是选区 → 跳过
```

- 真的只选了**一个字**时，起止端点不同，不会被误杀；
- `CompareEndpoints` 取不到结果时**退回原判据**（宁可放过，不能把真实选区弄丢）。

同类程序通用：浏览器、WebView2（本软件的界面、Electron 系）都走这套判据。

顺带把 UIA 诊断探针（`--uia-probe`）补了一位输出 —— 每条选区都打印 `折叠=true/false`。
下次再有"没选中却弹条"，跑一次探针就能直接看出是"折叠被当成选区"还是别的原因。

**实测确认**（探针查本机正在运行的 Electron 窗口）：

```
uia: 选区数 = 1
uia: 选区[0] = ""　折叠=true（折叠=true 表示只有光标，不是选区）
```

---

## v2.23.8 — 2026-11-02

### 没选中文字就不弹横条

用户报：「当前没选中文字也会弹出横条，要修复」。

查下来是**两条**独立的来路，都修了：

| 来路 | 以前为什么弹 | 现在 |
|---|---|---|
| **什么都没选中就按 Ctrl+C** | `ctrl_copy_bar` 把"空"也当成一次唤起，立刻弹一条空横条（再等 900ms 看有没有迟到的复制补进去） | 开着「没取到文字就不弹」时**先不弹**：等复制真落地，有字才弹（远程桌面 / 剪贴板管理器那种慢半拍照样接得住，只是晚 0.9 秒出现）；没字就什么都不做 |
| **拖选复核时拿"屏幕识别"当证据** | 复制 / 系统接口都没拿到文字时，退化成"看看屏幕上有没有字" —— 可屏幕上有字和"你选中了它"是两件事：拖滚动条、拖画布、拖窗口，只要落点附近有文字就可能认出来 | 开关开着时**只认"复制 / UIA 真的拿到了文字"**；拿不到就当没选中，不弹。屏幕识别兜底只在开关**关掉**时还用于自绘界面 / 游戏 |

设置项从「划选没取到文字就不弹」改名为 **「没取到文字就不弹」** —— 它现在覆盖两条路，
名字里不该再写"划选"。

另外把软件内「版本历史」补到了当前版本（之前最新一条停在 v1.5.16，与实际功能严重脱节）：
新增 v2.23.8 一条，写清本轮的"没选中不弹"以及前几版的框选改造与快捷键独占。

---

## v2.23.7 — 2026-11-02

### 文档补齐：README（GitHub 首页）与**软件内部的帮助页**

用户指出：「github 的 readme 没有更新，软件内部的帮助页面没有更新」。核对下来确实漏了：

| 位置 | 漏了什么 |
|---|---|
| `README.md`（GitHub 首页） | 没有**快捷键独占**这一条；体积说明还停在 `v2.6.0 / 6.68 MiB` |
| `README.en.md` | 整条「框选动作条」还是旧的"松手先停一下"描述，没有万能框选 / 快捷键独占 |
| **软件内**帮助 `⑤ 文字识别` | 写了"框完直接识别"，但没提**万能框选**这颗格子 —— 用户看完不知道还能"先框再挑" |
| **软件内**帮助 `④b 网格页` | 内置功能清单里没有万能框选 |
| **软件内**帮助 `⑦ 快捷键一览` | 完全没提热键撞车时怎么办（快捷键独占） |
| 英文帮助块 `helpCard.html` | 同上三处（English 界面看到的是这份） |

现在都补上了：

- README 功能表新增 **快捷键独占**，体积说明更新到 `v2.23.7 / 7.6 MiB`；
- README.en.md 把「Region action bar」换成「Runs on release + Universal capture + Exclusive hotkeys」三条；
- 软件内帮助 ⑤ 增加一段"想每次框完都自己挑？用万能框选"（并说明「复制图片」只在这条路上有）；
- ④b 的内置功能清单补上万能框选；
- ⑦ 增加"热键撞车了怎么办"整段（独占开关 + 系统保留键拦不住）；
- `helpCard.html`（英文界面用的整块帮助）同步这三处。

> 说明：这些是**打包进 exe 的前端资源**，所以只有发了新版才会到用户手上 —— 这一版就是。

---

## v2.23.6 — 2026-11-02

### 快捷键撞车时，**只激发本软件**

用户原话：

> 在这个软件里面设置快捷键，但这个快捷键跟系统的其他快捷键冲突的情况下。
> 那要保证这个快捷键只会激发我们这个软件里的功能。

**根因**：我们的热键判断一直发生在**消费线程**里（`Ev::KeyDown` 那条异步分支）——
等它跑起来，按键早就传给目标程序了，想拦也来不及。所以以前只能"两家一起响应"。

**现在的做法**：在低级键盘钩子回调里**同步**判一次，命中就 `return LRESULT(1)`
把这次按键截住 —— 钩子回调在按键进入目标线程队列**之前**执行，所以别的程序
（包括用 `RegisterHotKey` 占了同一组合的工具）**什么都收不到**。
截住的同时仍然照常投递给自己的消费线程，所以本软件照常响应。

三条硬规矩（都有注释和单测）：

- **我们自己注入的按键绝不吞**（`dwExtraInfo == SELF_INJECT_TAG`）——
  取词时模拟的 Ctrl+C、唤起外部软件的热键都靠它，吞了就自废武功；
- **Ctrl+C 绝不吞**：它是"借一下剪贴板"的复制键，必须放它过去目标程序才复制得成；
- **修饰键全等匹配**：录的是 `ctrl+shift+g`，那 `ctrl+g` / `ctrl+alt+shift+g` 都不算 ——
  否则用户会莫名其妙丢掉一片看起来无关的快捷键。

新增设置项 **「快捷键独占」**（通用 → 触发，默认开）。关掉即退回"两家一起响应"。

⚠ 拦不住的：`Ctrl+Alt+Del`、`Win+L`、`Win+Tab` 这类**系统保留键**在更上层就被处理了，
任何用户态钩子都拿不到；设置页与帮助里都写明了。当前独占的是**收藏夹热键**与
**网格页快捷键**（网格总开关关着时不占，免得白占一个组合）。

---

## v2.23.5 — 2026-11-02

### 把 v2.23.4 之后"查到但没修"的 4 项一次清掉

| 项 | 原来什么样 | 现在 |
|---|---|---|
| **二维码结果窗按 Esc 会丢** | 全局键盘钩子的 Esc 兜底直接 `hard_close_region`，绕过 `ocr_cancel` 里"把结果窗还回来"那段；钩子通常先于页面拿到 Esc，于是结果窗假装消失 | 抽出 `cancel_region_flow()`（清句柄 + 关遮罩 + 还原结果窗），`ocr_cancel` 与 `hard_close_region` 都走它（`QR_HIDDEN_FOR_PICK` 用 `swap`，幂等） |
| **提交后"5 秒无心跳"兜底失效** | 判据是 `REGION_BEAT == 0`，可它只会被写成非零时间戳；页面 `commit()` 里 `stopBeat()` 之后，这条永不成立，只剩 30 秒总闸 | 判据改成"最近一次心跳距今 > 5 秒"（`region_beat_stale`，带单测）；时钟回拨按"刚跳过"处理 |
| **上一轮的看门狗会杀掉新遮罩**（顺带查出来的） | 看门狗只认窗口名。用户关掉再立刻重开时，上一轮的线程在新窗口上继续跑，而新窗口心跳还是 0 → 被判"页面没活"强杀 | 每次开窗领一个 `REGION_GEN` 轮次号，看门狗每轮先比号，不是自己那一轮立刻退出 |
| **`MODE === 'app'` 整套分支是死代码** | 点选程序早就走 `picker.html`，这段永远不执行，却让人以为 region 还兼着点选 | 删掉该分支、`app` 的提示语、以及 `bail` 里那段只为它写的注释 |
| **尺寸标签竖直方向没夹** | 框贴着屏幕底部时，「宽 × 高」会掉出视口 | 上/下/左/右四个方向都夹 |

顺带：`region.html` 里"90 秒总闸"的说法改成实际的 30 秒；`lastAct` 的注释改成
"上次**执行过**的动作"（非停留模式的自动提交也会记账，这是想要的）。

---

## v2.23.4 — 2026-11-02

### 收尾复核：把 v2.23.3 那条链路上的坑补干净

v2.23.3 发布后按要求把整条链路重审了一遍，下面这些是审出来的（不是新功能）：

**会坏功能**

- **`万能框选` 加不进横条**：`toggle_bar_engine_impl` 的准入是一串手写的
  `&& engine != config::BAR_XXX`，`@any` 只加进了配置层判据 `is_bar_sentinel`，
  没进这条 —— 设置页点「＋ 加进横条」会被后端**静默拒掉**（点了没反应、列表也不变）。
  两处判据现在是**两个独立的坑**，各钉了一条测试。

**修掉的细节**

- 默认分支里 `phase='adjust'` + `commit(MODE)` 的多余赋值（会误导后人）；
- 「万能框选」图标容器 `width/height:100%` 在没给确定高度的宿主里会塌成 0，
  加 `min-width/min-height` 兜底；同时**去掉写死的 `max-width:22px`** ——
  那会让「外观 → 图标大小」调大之后这一格永远比邻居小一号；
- **英文帮助里 ⑤ 还写着旧流程**（"松手先停一下 → 动作条 → 双击执行"），
  和 v2.23.3 的实际行为相反 —— 已改写，并补了一段"想挑就用万能框选"；
- 字典里三条**死词条**（改版前的设置文案）清掉，1318 → 1314 条；
- `region_translate` 注释里残留的 `regionHold` 更新为 `regionAdjust`。

### 框选遮罩里的 9 处（这轮重审才发现的）

| 问题 | 症状 | 修法 |
|---|---|---|
| `#dim` 自己声明 `cursor: crosshair` | 调整阶段的 resize / move 光标**从来没出现过**（指针底下的元素永远是 `#dim`） | 光标交回 body，JS 改 body 才生效 |
| `#dim` 34% + `#sel` 阴影 34% 叠了两层 | 选区外 56%、**选区内仍有 34%** —— 选中的内容看着跟没选一样暗 | 有选区后 `#dim` 让位，只由阴影"掏洞"；还没选区时不显示 `#sel`（去掉按下瞬间"再暗一档"的闪烁） |
| 动作条无条件画 5 颗 | 翻译 / 识图 / OCR 关掉后仍然能点，点了白框一次（后端才拒绝） | 页面按 `transEnable` / `imgEnable` / `ocrEnable` 过滤；后端 `region_action` 也补了第二道 |
| `keydown` 抢回车 | Tab 到「翻译」再按 Enter 会执行**高亮那颗**（常常是识别） | 焦点在动作条上时让按钮自己响应 |
| `commit` 原样发出负坐标 | 「拖内部平移」把框挪出屏幕后执行，截图带一条黑边 | 发之前夹到视口内 |
| 没有 `pointercancel`、`pointermove` 不看 `e.buttons` | 在窗口外松手后，鼠标一动框就跟着跑（"橡皮筋"） | 补 `pointercancel` / `blur`，并用 `e.buttons === 0` 结束手势 |
| 小框（<24px）点内部会把选区毁掉 | 框一个图标想挪一下，一点就重来 | `hitTest` 对小框整块返回 `move`；顺便修掉"小框正中判成左边缘" |
| `buildBar()` 无条件重建 DOM | 配置晚到几十毫秒时重建，正按着的按钮被摘掉 → 点了没反应 | 结构没变就只更新高亮/文案 |
| `holdMode` 在配置回来前按 `false` 算 | 开了「框选后可调整」但手快，仍被立刻执行 | 三态 `null` = 未知 → 挂起松手，配置落地再决定 |

另外：`placeBar` 的兜底夹取（窗口比动作条窄时左边被切掉）、`#size` 标签的右边夹取
（框到右上角时被裁半截）、起点也做边缘吸附（从边缘外 5px 起拖，那条边永远差 5px）、
`jlog` 补 `.catch`（`log_msg` reject 会自激成一串 IPC）。

### 设置迁移相关

- **导出丢设置**：`appSettings` 组的 keys 里缺 `regionAdjust`（也缺
  `barTriggerMode` / `barIdleSec` / `barAwayPx` / `barNeedText`），而导入侧会按
  `allow_keys()` **硬裁** —— 勾了「应用设置」导出、换机器导入，这几项静默回默认。
  已补齐（这四项是老问题，不是这次改名引入的）。
- **恢复旧备份会静默关掉开关**：Config 格式的备份是整份赋值，老备份没有
  `region_adjust` 这个键 → 解析成 `false` → 用户刚打开的开关被改回去。
  现在和 `apply_view` 对齐：键缺失 = 不动。
- **新的自定义引擎不能叫 `@any`**：`@ocr` 早就挡了，其余哨兵一直没挡 ——
  用户建一个同名引擎能保存成功，但渲染时哨兵先命中，他自己那条永远点不出来。
  现在按常量表统一挡（`config::reserved_sentinel_name`）。

**补的测试**

- `region.html?mode=ocr / img / qr` 三种都断言"框完直接执行 + 不出现动作条"；
- 设置页把 `@any` 加进横条后，这一行要渲染成**正式成员**（「万能框选」、
  不是 `@any`、不是「未命名功能」、且给得出「移出」）；
- 网格里点同一格也发 `region_any_start`（横条与网格共用 `runGridFunc`）；
- Rust：`@any` 入列表 / 去重 / 移出三段。

（详细的分项复核见 `docs/REVIEW-2026-11-02.md` 的「轮 82」一节。）

---

## v2.23.3 — 2026-11-02

### 框选：打开哪个就只做哪个；想"先框再决定"用新的**万能框选**

用户两次反馈，最后定成了这个分工：

> 「我通过文本识别功能，就只要文本识别功能就可以了，不要识图，不要翻译，也不要二维码。
> 需要相关的功能，我会特别打开的。」
> 「可以设置一个万能框选，框选之后就会像现在一样提示你要识图还是要识别文字，
> 还是要翻译，还是要做二维码的相关功能。」
> 「要注意这个功能，要能够加入横条和网格页。」

**普通入口（OCR / 识图 / 二维码）**
松开鼠标**立刻执行**你打开的那个功能 —— 不再弹动作条、不再问第二遍。
（v2.23.2 试过"停 0.6 秒后自动执行"，仍然要弹那条横条，用户认为没修好；现在直接不弹。）

**万能框选（新，`@any`）**
一个和「文字识别 / 识图 / 翻译」**同级**的功能格：

- 能加进**横条**（设置 → 引擎 → 横条上的引擎 →「＋ 加进横条」），位置可拖、图标可换、可移出；
- 能加进**网格页**（网格的「添加内容」→ 内置功能 → 万能框选）；
- 点它框选之后，才浮出动作条：**识别 / 翻译 / 识图 / 二维码 / 复制图片**，挑一个再执行；
- **「复制图片」只在这条路上有**（把框住的区域当图片直接进剪贴板）。

图标是一枚「四角选框 + 两条横线」，和 OCR 徽标、二维码那两颗并排也分得清。

**设置项改名**：`regionHold` → `regionAdjust`，语义反过来（现在 `true` 才停）。
键名换了之后老配置里那个 `regionHold: true` 会被当成未知键忽略，所以升级后**默认就是
"框完直接执行"**，不需要任何迁移代码。

---

## v2.23.2 — 2026-11-02

### 修复：选了用途，就按用途跑

用户原话：「我选择了文本识别，画完框之后，它不会默认进行文本识别，还会弹出一个横条来问你是要
翻译、图片识别还是什么。**我都一开始选了文本识别，为什么后续还要再选一个？**」

根因是 v2.16.0 的「框选后先停一下」把两件事捆在了一起：**留出微调窗口** 和 **必须再确认一次**。
现在拆开：

- 松手照停 **0.6 秒**（四角手柄 + 动作条），这期间仍然能拖角改大小、拖框内平移、点按钮换用途；
- **不操作就自动按你一开始选的那个用途执行** —— 不会再问第二遍；
- 动一下鼠标（>6px）就转成手动模式：双击 / 回车执行，和以前一样。
- ⚠ 自动执行用的是**本次框选的用途**（`?mode=`），不是"上次点过的动作" ——
  否则会出现"明明点了识别，自动跑的是翻译"，比多问一句更糟。记忆只留给双击/回车这种显式手势。
- 设置项随之改名为 **「框选后留一点调整时间」**（`regionHold` 键不变，老配置无需迁移）；
  关掉它仍然是"松手立刻执行"。

---

## v2.23.1 — 2026-11-02

全盘审视一轮，**只修 bug、不加功能**。24 个功能性缺陷，其中四个是"功能整体不可用"级别。
详细记录见 [docs/REVIEW-2026-11-02.md](docs/REVIEW-2026-11-02.md)。

### 修复：整条链路断掉的

- **Ctrl+C 取词回来了**。v2.6.7 迁移到自研宿主那次提交，把键盘钩子里 `VK_C` 的分支整段删了 ——
  配置项、设置页开关、帮助里的"按 Ctrl+C 也会弹"却全留着。于是键盘选词（Ctrl+A / Shift+方向键）
  之后按 Ctrl+C **永远不弹条**，也没有任何提示。现在按原实现补回（含"没复制到东西也弹空条，
  900ms 内复制落地再补文字"）。
- **托盘状态会刷新了**。`TrayIconBuilder::build` 从没把托盘登记进查找表，于是
  `tray_by_id("qs-tray")` 恒为 `None`、`refresh_tray` 每次"找不到托盘，跳过"：
  点「暂停使用」之后图标、悬停提示、菜单文案一个都不更新 —— 菜单还写着「暂停使用」，
  点下去其实是恢复。顺带修掉由此暴露的死锁隐患（菜单回调在持锁期间执行，
  而回调会反过来再锁一次 → 修好刷新就会挂死主线程）。
- **有道翻译 / 有道 OCR 能用了**。签名 `input` 以前写成 `sha256(q)`，官方规则是
  "前 10 个字符 + 长度 + 后 10 个字符"；翻译响应的 `translation` 是**字符串数组**，
  以前按 `[0].dst` 取对象字段 —— 两处任一都让请求必然失败（而且照常计费）。已按官方口径改，
  并加单测钉住"按字符不按字节"的截断规则。
- **配置损坏后能救回来了**。① 恢复候选按原始文件名排序，`config.json.bak` 恒排在
  `config.auto(<时间>)` 前面，"最新"永远是那份没有时间戳的旧 bak（会恢复出几年前的状态）；
  ② 主文件解不开时的锁写闸门把自救用的 `backup.key` 一起拦了 ——
  "重填备份密码再重启"这条路**永远无效**。

### 修复：特定路径下明显出错

- 恢复备份**丢网格页**（多页结构 / 每页内容 / 按应用切页 / 单项样式全都不跟着走）。
- 启动云同步把网盘里**最新的任意文件**当备份：每次启动下载它、恢复失败，还会顶掉真正的恢复点。
- 「立即重启」**固定卡约 10 秒**（单实例交班循环泄漏互斥体句柄，唯一的成功出口永不成立）。
- 切到「液态玻璃」把磨砂强度写库成 0：面板 / 右键菜单的磨砂消失，原值再也回不来。
- 绑定应用取图标时读错键名（`CONF.overrides` → `overrideIcons`），**手选的图标被 exe 图标覆盖**。
- 快捷键引擎「启动后再等」**填 0 会被存成 900**。
- 关掉「AI 优先」后识图：Ctrl+V 会**打进当时的前台窗口**（聊天框 / 文档），900ms 后还补一个 Enter。
- 拼音标转全角时**成对引号变两个开引号**，转半角只改左边那个（现在按出现次序成对处理，可往返）。
- 关掉翻译后，在框选动作条点「翻译」：先白跑一次 OCR，然后什么都没有。
- 二维码窗点「重新框选」再按 Esc，原来的结果窗**凭空消失**。
- 动作条点「识图」沿用上次绑定格子的引擎名单（忽略设置里勾的）。
- 设置页**备份页切过去不刷新**（刷新监听挂在早已不存在的顶栏按钮上）。
- 后端提示"已帮你打开设置页"后停在**上一次那页**（`qs://focus-tab` 只认顶栏页）；
  请求「关于」会落在「帮助」；设置页里按网格快捷键没反应（与钩子路径口径相反）。
- 「用默认程序打开文件」卡主线程 0.3~1s（`open::that` 会等启动器进程退出）。
- WebDAV 路径填错，测试连接仍报"连接成功、目录已就绪"。
- 更新装失败时提示"已回滚"，实际可能**一个 exe 都不剩**（回滚失败被静默忽略）。
- 某软件写入不带 NUL 结尾的剪贴板文本后，按 Ctrl+C 可能**直接闪退**（越界读，且发生在键盘钩子里）。
- OCR 多引擎**串场**：上一轮迟到结果会删掉新一轮已入账的条目、推一帧旧图旧文字，
  并把状态条提前标成"完成"。
- OCR **超时被当成可重试**：25s 超时 × 3 次 ≈ 76 秒空转，带图 POST 还可能重复计费。
- 翻译接口地址留空时**静默回落到硅基流动**（Key 被发往没选过的第三方），现在直接报"还没填地址"。
- 恢复备份后不同步本机真实状态（`autoStart` 只写配置不写 Run 注册表、`autoElevate` 不写 `elevate.pref`）。

### 英文界面

`ocr.html` 17 条、`qr.html` 1 条漏译 → **全部清零**。漏的全在「文本处理」那组：
根因是 `shared.js` 里文案改过措辞（顿号改分号、多了"编号"），字典里还是老句子 ——
键随文案漂移等于没译。新增 `tools/i18n-coverage.js` 用真 i18n 运行时跑真页面统计残留，
以后这类漂移能自动发现。

### 测试

- `tools/test-ui.js` 从 **681/691**（且中途抛异常、后面 119 条断言根本没跑）修到 **811/811**；
  10 条失败全是"测试没跟上改版"，其中一条正好掩盖了「备份页不刷新」这个真 bug。
- 新增 `tools/test-pages.js`（**36/36**）：覆盖 qr / qrgen / gridpreview / picker / toast / lock / update
  七个**从未被任何测试载入过**的页面。
- `cargo test`：**425 passed / 0 failed**。顺带发现 `parse_youdao_reads_lines_and_error_codes`
  丢了 `#[test]`（有人加测试时写重了），这条**从未执行过**。

---

## v2.23.0 — 2026-11-01

横条**空白处右键**不再"什么都不弹"：弹出「最近用过」，点一条就用当前这段文字执行它。
外加一轮全盘审视修掉的几个真问题（含一个一直存在的分类错误）。

### 1. 空白处右键 = 最近用过

老行为是"非引擎区右键什么都不弹"。可横条上到处都是图标之间的缝隙，右键落空时
用户只会觉得"右键坏了"。

「最近用过」这批引擎本来就已经在配置里（`recent_engines`，后端在使用时维护），
拿来当一棵快捷菜单零成本：不用新开窗口、不用新配置项、也不用再记一份"最近动作"。
点一条 = 走和点横条图标**同一条** `runGridFunc`，哨兵 / 绑定模型 / 普通引擎全都能跑。

- 一条记录都没有时**仍然不弹**（不给一个只有标题的空壳）；
- 面板 / 包裹菜单 / 收藏夹已展开时**不弹**（它们正占着横条下方，再叠一层会挡住）。

### 2. 动态文案现在也跟着语言走

i18n 只翻页面里**静态存在**的文本，JS 拼出来的标题扫不到 —— 英文界面下「最近使用」
一直露着中文。新增 `barT()`（转调 `QS_I18N.t`），把「最近使用」标题、它的说明、
以及新的「最近用过」菜单头都接上；词典里没收录的原样返回。

### 3. 审视修掉的问题

| 问题 | 影响 | 修法 |
|---|---|---|
| `.ts` 同时出现在视频分支和代码分支 | 匹配先到先得 ⇒ **所有 .ts 文件都被分类成"视频"**（编译器一直在报 unreachable pattern） | 从视频分支删掉 `ts`，留给代码分支（TypeScript 远比 MPEG-TS 常见） |
| `img_start_flow()` 无人调用 | 那层"清掉上一轮格子绑定"的壳成了死代码；将来谁照着它写新入口，就会出现"设了绑定又被清掉" | 删掉，把契约写进 `img_start_flow_inner` 的文档与 `img_start` 的注释 |
| `pick_grid_page()` 无人调用、与 `resolve_grid_page()` 算同一件事 | 两处逻辑并存，改一个忘另一个就是线上错位 | 删掉，保留带"空页回退"规则的 `resolve_grid_page` |
| `Resolved::is_default()` 无人调用 | 死代码，容易让人以为别处在依赖它 | 删掉，调用方直接看 `source == "default"` |
| `let mut send_one` 多余的 mut | 编译告警噪音，真正的告警容易被埋掉 | 去掉 `mut` |
| `docs/HELP(.en).md` 还写着"松开鼠标后开始识别" | 与 v2.16.0 起的"松手先停一下 + 动作条 + 双击执行"矛盾 | 两版文档同步改写，并写清开关位置 |
| 设置页拖拽失败只写 `console.log` | 正式版 WebView 里没人看得见，用户报"拖过去没反应"时无从查起 | 改写进日志（`log_msg`） |
| 新菜单用的是未定义的 `FAV_PINNED` | 一进那条分支就 ReferenceError（功能直接失效） | 改成真实的 `favPinned` |
| `qr.html` / `qrgen.html` / `gridpreview.html` **根本没引 i18n** | 英文界面下这三个窗口整窗中文（"没认出二维码""重新框选""拖动改尺寸"），而且一直没有页面级断言 | 三个页面补上 `i18n.js` + `i18n.en.js`；它们自己会读配置、也听 `qs://config` 广播，挂上就跟着切 |
| i18n 跳过整棵 `<select>` | 下拉框选项永远中文：格子样式（跟随默认 / 图标+名称 / 只图标 / 只名称）、点击行为、手感档位 | `SELECT` 从跳过表里拿掉（只换文本、不碰 `value`），字典里没有的选项文本原样保留 |
| 英文界面残留 123 行中文 | 用户在设置页切英文，一半卡片标题、格子页提示还是中文 —— 与 v1.5.13 起"英文界面完整替换"的承诺不符 | 新增 `_i18n_parts/23_gap_v23.json`（180 条，含 17 条 `标题 + <small>说明</small>` 整块译文），再补 4 条带占位符的规则（格数、三种功能格说明里的模型名） |

### 4. 审视范围（自动化 + 真机）

- **JS 语法**：`ui/*.js` 全部 `node --check`；
- **id 引用**：settings.js / bar.js / ocr.html 里 `$('x')`、`getElementById('x')` 逐个对
  对应 HTML 核（含动态创建的 id，如 `goField('目标','goTarget')`、`goIconSpec`、
  `ocrModelList`）；
- **命令名**：前端 `invoke('cmd')` 与后端 `generate_handler!` 注册表逐条比对（216 个命令）；
- **设置键**：`SWITCHES / SEGS / TEXTS` 声明式绑定表里 45 个键，逐个确认
  `apply_one_setting` 有分支（防"死开关"）；
- **死字段**：`Config` 的 124 个字段逐个统计引用数，没有只存在于配置里而没人读的；
- **编译告警**：清零（只剩 vendor 里 ureq 的一条第三方告警）；
- **README 中英**：功能表 22 行一一对应；
- **帮助编号**：①..⑩（含 ④b/⑤b/⑤c/⑧b）顺序连续、无重复；
- **英文界面**：12 个页面（设置 / 横条 / OCR / 框选 / 二维码 ×2 / 翻译 / 图标编辑 /
  选择器 / 提示 / 更新 / 锁屏 / 网格预览）逐个切英文后扫全部文本节点与
  `title`/`placeholder`/`aria-label`，逐条核对落点后补字典（见上表最后三行）。

## 验证

- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**
- 真机：空白处右键 → 菜单出现「最近用过 · 点一条就用当前这段文字执行」+ 最多 6 条；
  点一条 → 日志 `menu click: …` 且对应引擎被打开；面板展开时右键 → 不弹（不再叠层）
- 切英文后：菜单头显示 `Recently used — click one to run it on the current text`
- 英文界面审计（真机 + CDP，逐个 tab 抓中文行）：**123 行 → 14 行**，剩下 14 行里
  除「简体中文」（语言名按惯例显示母语）之外，全是**引擎名 / 用户自建条目**
  （"章鱼速贴快捷输入"、"workbuddy 控制台"、"百度"…）—— 按设计不翻译，
  和用户自己起的名字走同一条通道；
- 二维码窗 / 二维码生成窗 / 网格预览窗切英文：标题、按钮、空态提示全英文。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.22.0 — 2026-11-01

设置页里**把任意一个引擎直接拖进横条**：按住「全部引擎」里的一行，拖到上面「横条上的
引擎」里松手，它**就插在落点那个位置** —— 不用先点「添加到横条」（那样只会加在末尾），
再回头去拖一遍。

### 1. 解决的绕路

原来加一颗引擎是两步：点行上的「添加到横条」→ 它被 push 到**末尾** → 再回到上面的
列表里把它拖到想要的位置。780 个引擎里挑几颗摆位置，这个来回很费手。

现在一步：**拖过去，落点即位置**。

### 2. 三条路径都覆盖

| 拖的是 | 结果 |
|---|---|
| **不在横条上**的行 | 先加进去，再按落点移到位（`toggle_bar_engine` + `move_bar_item`） |
| **已经在横条上**的行 | 只改位置，**不会重复添加**（按当前下标算 `move_bar_item`） |
| 拖到别处松手 | **什么都不做**（宁可没加，也不要在用户手抖时偷偷加一颗） |

### 3. 实现要点

- 沿用 **pointer 事件**（不用 HTML5 拖放）：这个项目里原生 `dragstart` 在 WebView2 上
  出过「抓手在、按住拖不动」的假死，见 `dragState` 那段的注释。
- 行的标记用 **`data-drag-engine`** 而不是 CSS 类：设置页 `.item` 有十几种用途
  （备份文件、收藏夹、网格格…），拿类名当判据必然误伤。
- 加进去时的下标用**按下那一刻的 `barList.length`**，不等配置广播回包 —— `push` 的
  位置是确定的，广播早到晚到都不影响落点。
- 拖动中：被拖的行半透明、一个**幽灵**跟着指针、目标行上下画**插入线**、整张
  「横条上的引擎」卡片套一圈虚线强调色（"松手会放进这里"必须在松手前就看得见）。
- 幽灵 `pointer-events: none` —— 否则它自己会挡住"指针下面是哪一行"的判断。

## 验证

- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**
- 真机（CDP 合成 pointer 序列，设置页「引擎」页）：
  - 过滤框输入 `baidu` → 9 行可拖；把「百度（首页）」拖到列表第 2 行上沿 →
    `barList` 从 `[百度, 必应, Google, …]` 变成 `[百度, 百度（首页）, 必应, Google, …]`；
  - 拖动中：卡片描边 = true、幽灵 = 1、插入线 = 1；松手后幽灵清零、描边消失；
  - 拖一颗**已在横条**的（Google）到第 0 位 → 变成 `[Google, 百度, 百度（首页）, 必应, …]`，
    `barList` **无重复项**；
  - 拖到页面空白处松手 → `barList` 一字未变；
  - 切英文后小标题显示 `Drag to reorder (or drag a row in from the engine list) · …`。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.21.0 — 2026-11-01

横条上的图标**悬停 0.16 秒就出名字提示**（系统自带那条要等约 1 秒）。上一轮这个功能
试失败过一次（`TTM_ADDTOOL` 在 Rust 里恒返回 0），这次换了一条路，做成了。

### 1. 做法：自绘弹出窗，不碰工具控件

上一轮用的是系统 tooltip（`tooltips_class32` + `TTM_ADDTOOL`）：Rust 里 `ADDTOOL`
**恒返回 0**，而同一份结构体、同一个句柄用 Python + ctypes 走同一路径却返回 1
（`TTM_SETMAXTIPWIDTH` 在 Rust 侧也能正常返回 -1，说明消息通路没问题）。

这一版**彻底绕开 TTM**：自己注册窗口类 `QuickAchieveTipWnd`，自己在 `WM_PAINT` 里
用 GDI 画（底色 + 1px 描边 + `DrawTextW`）。不依赖工具控件的任何内部语义，
出问题只看自己的代码。

- 窗口样式：`WS_POPUP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
  —— 不进任务栏、不抢焦点、永远在横条之上；
- `WM_NCHITTEST` 返回 `HTTRANSPARENT`：**鼠标穿透**，提示窗永远不抢点击，也不会
  因为它压在图标上而让页面收到"指针离开"，把提示自己闪掉；
- 圆角用 `SetWindowRgn` + `CreateRoundRectRgn` 裁出来（不裁的话四角会露出方形底色）；
- 字体 `Microsoft YaHei UI`，负高度 = 字符高度，跟网页里的 `font-size` 对得上；
- 画完立刻 `GetDC` 直画一帧 —— 这条路径**不经过消息泵**，窗口一出现就有内容，
  不会出现"先空一下再画出字"。

### 2. 摆放：优先上方，放不下就放到横条下面

锚点用的是**图标的矩形**而不是一个点 —— 只有这样才知道"上面还有没有地方"。
优先放在图标上方；上方放不下时**不翻到图标下方**（横条自己就在下面，翻下去正好
盖住用户想看的图标），而是翻到**整个横条窗口的下方**。水平居中并夹在显示器工作区内
（多显示器按锚点所在的那块算）。

### 3. 前端

- 160ms 延迟出提示，鼠标一移开就收；
- 显示期间**临时摘掉原生 `title`**（不摘的话系统提示 1 秒后还会补一条一模一样的，
  看起来像"闪两次"），离开时再还回去；
- 拖动格子时不弹（会挡着看落点）；横条收起（`qs://hidden`）时一并收掉；
- 配色跟随横条：`.stage.qs-dark` → 深色底 `#242424` + 浅字；否则白底 + 深字。

## 验证

- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**
- 真机（真光标 + 截屏取色）：
  - 悬停图标 → `bar_tip_rect` = `vis=1 rect=1978,1199,415,59`，鼠标移开 → `vis=0`；
  - **像素级核对**：深色主题窗内主色 `(36,36,36)` = `#242424`、文字 `(242,242,242)`、
    第 0 列 `(69,69,69)` = 1px 描边、第 1 列已是底色；**四角采样到的是横条背景**，
    证明圆角真的裁掉了；
  - 切浅色主题（`theme=light`、`.stage` 无 `qs-dark`）→ 白底 `(255,255,255)` +
    深字 `(39,32,30)`，四角同样露出背后内容；
  - 横条贴屏幕顶边（`y=0..162`）时悬停 → 提示落在 `y=178`（= 横条底 + 间距），
    **没有压住横条**。
- 日志：`tip: RegisterClassW -> 50209`、`tip: show (1978,1199,415,59) font=26px dark=true`。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.20.1 — 2026-11-01

修一个**「双击图标什么都没发生」**的启动 bug；顺带留了一个窗口诊断命令。

### 1. 提权重启把自己撞死了

开「默认以管理员身份运行」时，程序会 `ShellExecuteW(runas)` **拉起一个提权的自己**。
问题是：父进程这时**还握着单实例互斥体**（它在 `already_running()` 里建的），
子进程一启动就撞上它 → 判成"已经有一个在跑" → `exit(0)`；父进程那边则因为
"已经拉起提权实例" → 也 `exit(0)`。**两个都退，用户看到的是双击没反应。**

- 修法：提权重启时带 `--takeover` 参数（`ShellExecuteW` 只传得了命令行、传不了环境变量），
  子进程启动后把它翻译成 `QS_TAKEOVER=1` —— 这正是更新重启早就在用的"交班"机制：
  等父进程把互斥体让出来再继续，最多等 10 秒。
- 验证：日志出现
  `takeover: 提权重启实例，等上一个进程让出单实例互斥体` →
  `takeover: 已接手单实例互斥体（老进程已退出）` → 正常启动；
  改动前连续三次启动全部失败，改动后**第一次就成功**。

### 2. 新增 `window_debug` 诊断命令（内部用）

把横条窗口的真实身份打出来：`hwnd / 类名 / 标题 / 是否可见 / 屏幕矩形`。
本轮的用途是排查"原生悬停提示"的句柄语义 —— 结论是 `bar_hwnd()` 确实是真窗口
（`class="Window Class"`、`title="QuickAchieveBar"`），位置 `(-20000,-20000)` 只是
横条当时处于隐藏态。

### 3. 原生悬停提示：本轮**没做成，已整体移除**

想给图标加 160ms 的快速提示（原生 `title` 要等约 1 秒）。选了系统 `tooltips_class32`，
但 `TTM_ADDTOOL` 在 Rust 里**恒返回 0**（工具登记失败），而**同一份结构体、同一个句柄**
用 Python + ctypes 重放却返回 1（`cb=72`，偏移 0/4/8/16/24/40/48/56/64 完全一致，
`TTM_SETMAXTIPWIDTH` 也能正常返回 -1，说明消息通路没问题）。
试过 owner 换桌面窗口、uId 换 0、换 `TTF_SUBCLASS|TTF_IDISHWND`、带真实文本指针 ——
五种组合全部 0。

结论：问题在 windows-rs 这条调用路径上，不在 TTM 语义；**没有继续在里面赌**，
相关代码与前端钩子已全部删除（仓库里不留死代码），`window_debug` 保留。

## 验证

- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**
- 启动：改动前 `not admin, trying to relaunch as admin` 之后必然 `another instance is running, exit`；
  改动后一次成功，日志确认交班生效。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.20.0 — 2026-11-01

横条上的格子可以**拖出去扔掉**：长按拎起来，拖到横条外面松手 = 从横条移出。
移出前会先变红（幽灵 + 横条各一圈红框），不会"松手才知道"。

### 1. 为什么这件事之前做不了

横条窗口是 max-content 的小窗，两条机制会打架：

- 「鼠标移远就收起」的守卫只看指针到横条的**距离**（默认 400px），拖出去几百像素它就把
  整个窗口收掉 —— 拖拽断在半路，用户看到的是"拖出去就没了"；
- 指针一离开窗口，`pointerup` 未必还能送到页面，松手可能压根没人接。

### 2. 修法

- 新增 `bar_drag_hold(on)` 命令 + `BAR_DRAG_HOLD` 标记：**拖动期间让守卫闭嘴**
  （收条对拖动来说永远不是想要的结果）。松手/取消/横条收起三处都会复位 ——
  最后一条是兜底：页面要是半路崩了，标记一直挂着会让横条再也"移远收起"。
- 靠 `setPointerCapture` 保住窗口外的事件（长按拖动本来就有）。
- 判定用**垂直方向离开**（横条上下各 14px）或横向离开 24px：横向在横条内部左右移动
  是"换位"，那颗格子本来就可能被拖到最左/最右，不能拿"超出最后一颗"当判据。
- 松开时 `toggle_bar_engine(key, false)` —— 和右键「从横条移除」**同一个命令**，
  不另开一套删除逻辑。分隔线不给移（没有名字，移掉之后没法从设置里加回来）。

## 验证

- 真机：横条 8 颗 → 长按第 1 颗（百度）→ 下拖 90px（越过横条底）→
  幽灵出现 `qs-will-remove`、横条出现 `qs-removing`、`barDrag.outside = true`；
  松手 → `barList` 从 8 项变 7 项且「百度」消失、横条仍在、幽灵清空；
  **重启实例后再读 `barList`**：百度仍然不在（确实落盘）。
- `cargo test --release`：421 通过 / 0 失败 / 2 忽略。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.19.0 — 2026-11-01

网格页可以把格子**直接拖到另一页**：拖到网格左右边缘停一下，它就落到相邻那页的末尾，
视图自动翻过去让你看见它落在哪。

### 1. 为什么这样做，而不是"拖到边缘自动翻页继续拖"

一开始想做成浏览器标签那样"拖到边上自动翻页、继续拖"。但 `switchGridPage()` 会**整页重画**，
正在被拖的那颗 DOM 当场就没了 —— 要么把拖拽状态"跨页复活"（幽灵、槽位、索引都要重新接管，
改一处动全身），要么就让这一格**直接落到那一页末尾**。

选了后者：交互少一个"继续拖"的姿势，但语义清楚（送过去 = 放到那页最后），
实现上也不会在两页之间留下半吊子的状态。

### 2. 细节

- **靠边判定**：距格子区左右边缘 64px 内、停 **420ms** 才算数（太短会误触）。
  判定跑在 `gridDragMove` 的**最前面**，在"换位冷却 90ms 提前 return"之前 ——
  否则指针停在边缘、冷却期内一动就被 return 掉，计时永远起不来。
- **不循环**：第 1 页往左、最后一页往右都不会绕到另一端；那边没有页就什么都不做。
- **提示**：靠边时横条内侧亮一条蓝边（`.qs-gedge-l/-r`），松手后 toast「已把「X」送到「第 2 页」」。
- **落库**：两页各发一次 `set_grid_items`，成功后再切页重画；任一失败就重画并提示，
  不留下"内存里搬了、磁盘上没搬"的错位。

## 验证

- 真机：3 页网格（第 1 页 8 格）→ 长按第 1 颗 → 拖到右边缘 →
  `class` 里出现 `qs-gedge-r` → 420ms 后自动落到第 2 页：
  页内计数 `[8,0,0] → [7,1,0]`、当前页 `0 → 1`、拖拽态清空；
  `grid_config` 复核磁盘数据同样 `[7,1,0]`（真的落盘，不是只改了内存）。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.18.1 — 2026-11-01

动作条开始**记住上次用过的那一个**：固定用"翻译截图"的人，第二次起连按钮都不用点 ——
框完直接双击。

### 1. 行为

- 第一次框选：双击执行的是**这次框选的用途**（`Ctrl+Alt+O` → 识别，二维码入口 → 二维码）；
- 之后：双击执行**上一次点过的动作**，动作条上高亮那颗、提示也写清"双击翻译"这种话，
  不会出现"我以为还是识别"。

### 2. 两个实现决定

- **记录在后端做，不在页面里发 `set_setting`**：页面提交完立刻就被销毁，那条 IPC 很可能
  还在队列里就随窗口一起没了 —— 表现是"点了翻译，下次还是识别"。现在是在 `region_action`
  的命令栈里同步写，可靠得多。
- **白名单归一（`normalize_region_action`）**：只认五个动作名，脏值一律空串而不是硬塞进配置 ——
  这个值会被当成"下次双击的默认动作"，写脏了等于默认动作坏了。
  注意它和 `parse_region_action` 的语义**故意不同**：执行侧认不出来要按 OCR 跑（宁可多识别
  一次也不能没反应），记录侧认不出来就当没记录。

- **只在"停留"模式下生效**：关掉「框选后先停一下」时，仍然按这次框选的用途直接跑 ——
  否则"开 OCR 窗口却翻译了"会莫名其妙。

## 验证

- 真机：首次点「翻译」→ 配置记成 `trans`；再框一次 → 高亮 `trans`、提示 `双击翻译`；
  双击 → 翻译窗弹出且源文本 = 刚识别的字，**OCR 结果窗没有误开**。
- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**（新增：五个合法动作名原样保留，
  六种脏值一律归一成空串）。

## 升级说明

无需改配置，替换 exe 即可。第一次用还是按当前用途，点一次就记住了。

---

## v2.18.0 — 2026-11-01

框选动作条多了第 5 件：**翻译** —— 截一段外文，点一下直接看到译文，不用再
「识别 → 全选复制 → 开翻译 → 粘贴」。

### 1. 为什么值得单独做

动作条原来四件（识别 / 识图 / 二维码 / 复制图片）里，**没有一件能直接得到译文**。
而"截外国文档/报错/网页 → 想要中文"是最常见的场景之一，用户以前要绕四步、
其中"复制粘贴"纯粹是在替软件搬数据。

现在：框选 → 点「翻译」→ 后端**先把这块区域认成文字**，再把文字直接当翻译窗的输入。
用户看到的第一个界面就是译文，中间那一步不可见。

### 2. 用哪家 OCR

走 `ocr_plan_with_local_fallback` 的**第一家**，也就是「用户默认引擎，缺凭据时临时补本地」。
不在这里另开一套选择逻辑 —— 否则"翻译里的识别"和"识别里的识别"会跑出两种结果，
用户没法解释为什么同一张图两处识别得不一样。

翻译本身用**设置里的默认翻译引擎**（`trans_start(text, None)`），不跟着 OCR 引擎走 ——
OCR 和翻译是两条独立的技术栈，强行联动只会让两边都别扭。

### 3. 失败也要有反馈

- 框出来是空白区域 → 「这块区域里没识别到文字，换一块试试」（不是静默什么都不发生）；
- 识别报错 → 把引擎的原话带出来；
- 在线引擎要几秒 → 先弹一句「正在识别并翻译…」，否则用户以为点漏了。

## 验证

- 真机（CDP 驱动，dpr=2）：动作条 5 个按钮 `识别 | 翻译 | 识图 | 二维码 | 复制图片`（宽 455px）；
  框住测试文本窗 → 点「翻译」→ 翻译窗弹出，源文本框内容 = 刚识别的 32 字；
  空白区域点「翻译」→ 日志 `ui: 识别失败：这块区域里没有识别到文字`，不误开空窗。
- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**（`parse_region_action` 增 `trans` 断言）。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.17.0 — 2026-11-01

横条**长按拖动就能换位置**：位置不对不用再进设置里改下标，拖一下、松手、就存下来。

### 1. 怎么用

在横条任意一颗格子上**按住约 0.3 秒** —— 它会变半透明并跟着鼠标走（其余格子自动让位），
拖到想要的位置松手即保存；**分隔线也能拖**。

- **不是"按下就拖"**：横条上点一下就执行，如果按下即拖，普通点击会变成"抖一下就换位置"。
  所以门槛是长按 320ms，按下后手指/鼠标移动超过 5px 立刻取消长按（快速点击仍然干净）。
- **拖完那一下不算点击**：松手后 400ms 内屏蔽 click，否则刚拖完就执行、横条当场消失。
- **落点是真实移动 DOM 节点**，不是 CSS 平移：flex 会让其余格子自然让位，松手时 DOM 顺序
  就是最终顺序，不需要再算一次"该插到第几位"。

### 2. 为什么另开一个 `data-rkey`

重排需要"这颗格子是 `bar_list` 的第几项"。直觉上该用 `dataset.engine`，但有几个内置格子
（`@ocr` / `@qr` / 收藏夹…）**故意不填**它 —— 那个字段是给右键菜单认人的，填上之后
「换图标 / 从横条移除」会突然出现在它们身上（不是本轮要改的事）。

所以渲染收尾时统一盖一个 `rkey`：`renderBar` 严格按 `bar_list` 逐项建一个子节点，
第 i 个子节点就是 `bar_list[i]` —— 用这条对应关系盖章，比在十几个分支里各填一遍靠谱
（漏一个分支就少一颗能拖的格子，还很难发现）。

拖动后如果 DOM 项数与配置项数对不上，**直接回滚重画**，绝不把一份长度不符的顺序写回后端。

## 验证

- 真机（CDP 长按 + 拖动，dpr=2）：
  - 长按 430ms → `.qs-drag-ghost` = 1、被拖格 `.dragging` = 1；
  - 把第 1 颗拖到第 3 位 → DOM 与 `CONF.barList` 一起变成 `必应, Google, 百度, |, …`；
  - 松手后幽灵清空、横条仍在（拖完没被当成点击执行掉）；
  - **重启实例后再读配置**：顺序仍是拖后的那一份（确实落盘）；
  - 没有 `dataset.engine` 的 `@ocr` 格子留在原位、不被误伤。
- 英文界面：帮助里新增的「Long-press to reorder」正常显示，该块内无中文残留。

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.16.0 — 2026-11-01

两处**纯鼠标**的提速改造：**一次框选能当四种用途用**（还能拖角微调），
**一次划词能同时跑好几家**（Shift 打勾，不用重新选字）。

### 1. 框选之后先停一下（新交互，默认开）

老流程是「松开鼠标 = 立刻识别」。问题是框选这一步**定位成本最高**（手要在屏幕上
精确对位），而框歪 5 像素只能整段重来；想换个用途（比如本来想识图却按了 OCR）更是
得退出去改设置再框一遍。

现在松手后停在「可调整」状态：

| 操作 | 行为 |
|---|---|
| **拖四角 / 四边手柄** | 改大小（8 个方向，光标会跟着变） |
| **拖框内** | 整块平移（保留 40px 在屏内，拖不丢） |
| **拖到屏幕边缘 8px 内** | 自动贴边（想框"一整块面板"时手抖那几像素被吃掉） |
| **双击 / 回车** | 按当前用途执行 |
| **点动作条** | 换成别的用途再执行 |
| **Esc / 右键** | 取消 |

**动作条**上是四件事，全部复用已有链路：

- **识别** —— 走当前默认引擎 / 「同时识别」名单（与原来完全一致）；
- **识图** —— 按图搜索；
- **二维码** —— 解析这块区域里的码；
- **复制图片** —— 直接把这块区域塞进剪贴板（新命令 `region_copy_image`，
  走 `clip::set_image` 的 CF_DIB 路径），贴进聊天窗口/文档格式不丢。

嫌多一次点击可以在「**通用 → 触发 → 框选后先停一下**」关掉，行为立刻退回
「松手即执行」的老样子 —— 两条路都留着，不是强改。

**没做放大镜**：真放大要先把整屏预截一张（每次框选多一次全屏抓图 + 一份内存），
代价和风险跟收益不成比例，所以这一版只做"手柄 + 像素级坐标",不做像素级取色。

### 2. 横条：Shift+点击 = 本轮并行多选

老横条只有一种点击语义「执行 + 收条」，一颗图标绑一家。想对比两家翻译，得
「跑一次 → 再把同一段字选一遍 → 点第二家」—— 那一次重新划选纯属浪费。

现在：

- **Shift+点击** = 只**打勾**（描一圈蓝环、不执行、不收条），再点一下取消；
- **普通点击**任意一颗 = 已勾的 + 这一颗**合并成一次**跑（`@ocr:a+b` 这套后端
  早就有了，网格页的「多选模型并行」用的就是它），一次划词拿到多份结果；
- 换一段文字 / 收起横条会自动清空勾选（不会留下"想不起来什么时候点的"高亮）。

只对**绑定模型**的格子有效（文字识别 / 识图 / 翻译）；普通搜索引擎没有"合并"语义，
Shift 点它们照旧执行。

### 3. 兼容与实现

- 配置只多一个键 `region_hold`（默认 `true`）；老配置没有它 → serde 默认开。
  备份恢复时缺这个键**保持当前值**，不会被一份旧备份改掉。
- 框选页三条老命令（`ocr_region` / `img_region` / `qr_region`）**一行没改**；
  新增 `region_action(action, …)` 只做分发，白名单外一律当 OCR ——
  宁可多识别一次，也不能让用户框完之后"什么都没发生"。
- 框选页从 `sx/sy/cx/cy` 四个散变量收成一个 `rect`：绘制、命中判定、发给后端的
  坐标全部由它派生，加"调整"之后不会出现两套坐标打架。

## 验证

- `cargo test --release`：**421 通过 / 0 失败 / 2 忽略**
  （新增 `region_action_falls_back_to_ocr`：四个动作 + 五种脏值全部回落到 OCR）
- 真机（CDP 驱动，dpr=2）：
  - 拖框 570×120 → 松手后 `phase=adjust`、动作条 `flex`、8 个手柄可见；
  - 拖右下角 -/+80×60 → 570×120 变 650×180，坐标不变；
  - 拖框内 +30×20 → 位置变、尺寸不变；
  - 点「识别」→ 结果窗出字（37 字 / 193 字两次实测）；
  - 点「复制图片」→ 遮罩关闭、剪贴板 `CF_DIB` 有图（同时无文本）；
  - 关掉 `regionHold` → 松手直接 commit（日志无 `adjust:` 行），OCR 照常出结果；
  - Shift 多选：勾 A → `pickIds=[baidu]`；再勾 B → 两颗亮；再 Shift 点 A → 取消；
    普通点 B → 日志 `bar: 并行执行 @trans:baidu+google`，翻译窗打开。
- 设置页：新开关默认勾选、点掉后 `regionHold=false`、再点回来 `true`；
  切英文后标题 `Pause after selecting a region`、帮助里的 Shift 与 OCR 段落都有译文。

## 升级说明

无需改配置，替换 exe 即可。默认行为变了**一处**：框选松手后要先双击/点动作条才执行
（想回到老样子就关掉「框选后先停一下」）。

---

## v2.15.0 — 2026-11-01

**全盘更名：Quick Search → Quick Achieve**，仓库同步改为
`github.com/QQQOrange/QuickAchieve`；帮助与关于页按当前功能重写。

### 1. 更名范围

| 位置 | 旧 | 新 |
|---|---|---|
| 产品名 / 窗口标题 / 托盘 | Quick Search | **Quick Achieve** |
| 可执行文件 | `QuickSearch.exe` | **`QuickAchieve.exe`** |
| Cargo 包名 | `qs-hw` | **`quick-achieve`** |
| 宏 crate | `qs-macros` | **`qa-macros`** |
| 数据目录 | `Quick search data` | **`Quick Achieve data`** |
| 备份目录 / 后缀 | `QuickSearch back` / `.QuickSearch` | **`Quick Achieve back`** / **`.QuickAchieve`** |
| `%APPDATA%` 兜底目录 | `QuickSearch` | **`QuickAchieve`** |
| 仓库地址 | `QQQOrange/QuickSearch` | **`QQQOrange/QuickAchieve`** |

代码、界面文案、i18n 词典、托盘菜单、窗口标题、User-Agent、更新检查地址、文档、
构建与发布脚本全部同步 —— 全仓库已无旧名字残留。

### 2. 升级不丢数据（重要）

- **数据目录 / 备份目录**：启动时若发现新名字目录不存在、老名字目录在，**就地改名**
  （同盘 rename 是瞬时的，不复制、不多占空间）。改名失败（跨盘、权限）则继续用老目录，
  功能不受影响 —— 不会让用户看到"设置全没了"。
- **备份文件名**：新备份写 `.QuickAchieve`；**老备份 `.QuickSearch` 照常列出、能恢复、
  参与"只留最近 10 份"**（读写双兼容，只写新后缀）。
- **开机自启**：写新自启项的同时删掉旧的 `QuickSearch` 项 —— 否则它会指向一个
  已经不存在的 exe，开机静默失败。
- **`%APPDATA%` 老目录**：安装版用户的老配置仍在迁移链路里（新旧名字都找）。

### 3. 帮助页 / 关于页

- **关于**：补上定位说明、能力清单、常用快捷键、数据位置；版本、更新时间、渲染方式、
  仓库地址保持不变，仓库按钮指向新地址。
- **帮助**：① 增加「触发方式二选一（选中即弹 / 按住 Ctrl 才弹）」；新增
  **④b 网格页**（快捷键、编辑态、长按拖拽、多选模型并行、多页、按应用绑定、实时预览）；
  ⑩ 数据位置改成实际形态（便携目录优先，只读位置才退回 `%APPDATA%`）。
- 英文界面同步：`helpCard` 整块与关于页新增行都有对应英文（切换语言可验）。

### 4. 文档

- `README.md` / `README.en.md` 同步更名与仓库地址，功能表补上网格页编辑、一键多模型、
  OCR 状态条，快捷键说明改到当前默认（`Ctrl+Shift+G` 网格 / `Ctrl+C` 取词 / `Ctrl+Alt+O` 识别）。
- `docs/HELP.md` / `docs/HELP.en.md` 的快捷键与两套弹层说明一并纠正。

## 验证

- `cargo test --release`：**420 通过 / 0 失败 / 2 忽略**
  （新增 `backup_suffix_accepts_renamed_and_legacy`：新旧备份后缀双认）
- 真机升级演练：把老目录 `Quick search data` 与 `QuickSearch back` 放在新 exe 旁边启动 →
  日志 `rename: 目录已更名 …`，两个目录都变成新名字，配置原样读出（`version=2.15.0`、
  `ocrEngine` 仍是用户设的那家），未出现"设置丢失"
- 界面：窗口标题 `Quick Achieve 横条 / 设置`；关于页 8 行齐全、仓库按钮 `QQQOrange/QuickAchieve ↗`；
  帮助目录含 ④b 网格页；切英文后同页显示 `Capabilities / Hotkeys / Data location` 与
  `④b Grid page: one tile, one action, summoned by hotkey`

## 升级说明

替换 exe 即可，数据自动迁移。注意 **exe 改名了**（`QuickAchieve.exe`）：
桌面快捷方式 / 任务栏固定项如果指向旧文件名，需要重新指向一次。

---

## v2.14.1 — 2026-11-01

修掉 OCR 结果窗的两个问题：**结果没回来前窗口一直闪**，以及**状态条说"识别完成"
但只显示一家（或一家都没有）的结果**。两个问题出自同一个根因。

### 1. 根因：每家结果回来都去"再建一次窗"

多引擎识别是"谁先回来先推谁"。老实现每条结果都调一次 `open_ocr_window`，
而它发现 `get_webview_window("ocr")` 还是 `None`（首窗还在建 —— 主线程排队 +
WebView2 冷启动要几百毫秒）就**又 build 一个同 label 的窗口**。本地引擎 20ms
就出结果，这一下几乎必然发生：

```
同 label 建窗 → 上一个窗口被销毁 → Destroyed 事件 → clear_ocr_session()
              → 本轮引擎结果缓存被清空 + 截图代次 +1
              → 后面回来的百度云 / 硅基流动结果全部对不上代次，永远不显示
```

窗口被反复销毁重建的过程，就是用户看到的**持续闪烁**；缓存被清掉，
就是**"识别完成"但结果缺失**。

### 2. 修法

- **建窗单次化**：新增 `OCR_WIN_BUILDING` 守卫，谁在建就等谁，绝不再建第二个；
  建完（成功/失败）立刻放开，失败也不会把功能锁死。
- **推送从 14 轮盲推改成 1 帧**：老 `open_ocr_window` 每次要循环 14 次
  （90→260ms，约 2.6s）重发同一份快照 —— 3 家引擎 × 14 轮 = 40+ 次整页重画，
  本身就是闪烁源。现在：每条结果推一帧 + 页面首帧就绪（`ocr_ready`）补推一帧
  + 页面加载时自己 pull 一次，三条路覆盖"推早了页面还没监听"，且不刷屏。
- **每条结果只推一次**：`focus_ocr_window()` 只管把窗口提到前面，不再顺带推结果
  （以前一条结果推两帧，3 家就是 6 次重画）。
- **状态条原地更新**：`renderRun` 不再每次 `innerHTML=''` 重建，胶囊按引擎 id
  复用，只改 class/文字 —— 不再"闪一下、跳一下"。
- **完成状态与结果严格同序**：`finished` 以前是算出来的（`running==0 && queued==0`），
  可引擎线程是"先报 done，再把结果发回主循环入库/推送"——最后一家 done 的那一刻，
  它的结果还没进缓存、页面也没收到。现在 `finished` 只由 `ocr_run_finish`
  （所有结果入账并推完之后）置位，并在宣布完成**之前**再推一帧最终状态。

## 验证

- `cargo test --release`：**419 通过 / 0 失败 / 2 忽略**
  （新增 `finished_waits_for_all_results`：全部 done 但未收尾时不算完成）
- 3 引擎真机（本地 + 百度云 + 硅基流动），CDP 计数：
  - 结果页重画次数 **268 → 4**（含首帧与完成态各一帧）
  - `parts` 三家齐全（21 / 22 / 26 字），"都看"下三个文本框都有内容
  - 状态条 `识别完成 · 3 家 · 2.0s`，每家胶囊带各自耗时（32ms / 236ms / 2.2s）
  - 时序：结果推送帧（parts=3）**先于** `finished=true` 那一帧
- 单引擎冷启动（本地识别，窗口从零建）：窗口正常出现、21 字、`识别完成 · 1 家`
- 热窗复用（同一窗口跑第二轮）：仍只有 4~6 次重画，三家结果齐全

## 升级说明

无需改配置，替换 exe 即可。

---

## v2.14.0 — 2026-11-01

横条多了一种**触发方式**：只在按住 Control 时选中文字才弹。两种方式**互斥**，
设置里二选一，切换即时生效。

### 1. 两种触发方式（互斥）

| 方式 | 行为 |
|---|---|
| **选中即弹**（默认，= 老行为） | 正常选中文字就弹，不看修饰键 |
| **按住 Ctrl 才弹** | 只有这一次选中**按着 Control** 才弹；不按 Ctrl 划词什么都不发生 |

设置位置：**通用 → 触发 → 触发方式**（分段控件，只有一个会亮）。

为什么用"一个值"而不是两个开关：用户口径是"两者不可同时启用"。两个独立开关一定
能同时为真，之后"谁优先"又是一场扯皮；用一个枚举值（`always` / `ctrl`）表达，
数据结构上就不存在"并行生效"这种状态。

### 2. Ctrl 判定的可靠性

Ctrl 状态在**鼠标钩子回调里当场取快照**（`Ev::Down` / `Ev::Up` 各带一个 ctrl 位），
不在消费线程里现读 —— 消费线程是异步的，等它排到这条事件时用户可能已经把 Ctrl
松开了，现读会把一次正确的 Ctrl 划选判成"没按 Ctrl"而漏掉（Ctrl+C 取词早年就踩过
这个坑）。

判定口径：**按下时**或**松手时**按着 Ctrl 即算，两种常见习惯都覆盖（先按 Ctrl 再拖、
拖完才松开 Ctrl）。中间过程**不采样**：Move 事件密度取决于拖动速度（快拖会被系统
合并甚至一条都不发），拿它当判据会变成"慢慢划能识别、快速划识别不了"。

### 3. 兼容

- 老配置里没有这个键 → serde 默认 `always`，**升级后行为与之前完全一致**，
  不会因为升个版本就变成"必须按 Ctrl"；
- 脏值（手改成 `true` / `1` / `CtrlDown` / 空串）一律回 `always` —— 宁可多弹一次，
  也不能让横条因为这个值**再也不弹**；
- 备份导入：老备份没有这个键时保持当前值，不会被一份旧备份改掉。

### 4. 顺手修掉一个死开关

设置页的「选中文字就弹出横条」(`triggerSelect`) 以前**后端从没读过** —— 关掉照样弹。
现在它是划选这条路的总开关：关掉 = 鼠标划选与 Ctrl+A 都不再弹，与选哪种触发方式无关。

## 验证

- `cargo test --release`：**418 通过 / 0 失败 / 2 忽略**
  （新增：`sanitize` 的默认/兼容/脏值归一；`select_trigger_block_两档互斥` 四种组合）
- 设置页：老配置读到的就是 `always`；点「按住 Ctrl 才弹」→ 后端 `barTriggerMode=ctrl`、
  只亮这一个；点回 → `always`；重启后仍是上次选的那一档
- 真机（WinForms 输入框 + 真实鼠标 / 注入 Ctrl）：
  - `always` + 不按 Ctrl → 取词并弹条（12 字）
  - `ctrl` + 不按 Ctrl → 日志 `trigger: 触发方式是「按住 Ctrl 才弹」，本次没按 Ctrl —— 不弹`，**没有任何取词**
  - `ctrl` + 按住 Ctrl → 取词并弹条（11 字）
  - 关掉「选中文字就弹出横条」→ 日志 `trigger: 「选中文字就弹出横条」已关闭 —— 不弹`
- 钩子日志新增 `ctrl=` 位（`hook: mouse DOWN ... ctrl=true/false`）：
  以后用户报"按着 Ctrl 也不弹"时，第一眼就能看到钩子当时读到的修饰键状态

## 升级说明

配置结构只多了一个键（`bar_trigger_mode`，默认 `always`），替换 exe 即可。
想要"按住 Ctrl 才弹"：通用 → 触发 → 触发方式 → 按住 Ctrl 才弹。

---

## v2.13.3 — 2026-11-01

三件事：修掉**拖拽浮层"拎错了东西"**、给**多引擎 OCR 补运行状态**、把"耗时没反馈"的功能
统一到同一套提示。

### 1. 拖拽浮层与长按项不一致（+ 抖动）

**根因**：v2.13.2 把拖拽克隆体挂到了 `.stage`，而格子的样式全是
`.bar.qs-grid .qs-gcell` 这种**带祖先限定**的选择器 —— 挂到 `.bar` 外面一条都不生效，
克隆体就退化成"没有样式的白按钮/一串裸文字"，看起来像**另一个元素**（内部
`.qs-gicon/.qs-glabel` 同理）。现在挂进网格容器 `#engines`：样式天然命中，
`position:fixed` 仍然脱开网格布局、祖先也没有 transform，跟手位置不受影响。

**抖动**两道防线：

- 命中测试用的是**最终布局**，而格子还在 150ms 的 FLIP 补间里走 —— 指针卡在两格交界
  处会"A、B、A"来回换位。现在换位后**冷却 90ms**；
- 指针必须真正落在目标格**内部**（四边各让出一小块），压着边线不算。

另外 `renderGrid` 开头会把进行中的按下/拖拽收干净（配置广播等重画时不会留半截幽灵）。

### 2. 多引擎 OCR 的运行状态

以前是"谁先回来谁开窗"：本地 200ms 出结果就先弹窗，其余几家（硅基流动要 2~7 秒）
静默在后台跑，等待期间没有任何提示。

现在：

- **开跑就开窗**，窗口顶部多一条**运行状态条**：`正在识别 0/2 · 1.4s` + 每家一枚状态胶囊
  （排队 / 识别中·转圈 / 完成·用时 / 失败 · 跳过·缺凭据，hover 看原因）；
- 秒数是**本地走的计时器**（后端只在状态变化时推一次，否则数字会停住）；
- 全部结束定稿成一句：`识别完成 · 2 家 · 3.2s` / `识别结束 · 1 家成功、1 家失败`
  （配色蓝→绿/红），并在**多引擎或有失败**时额外弹一条右下角提示（单引擎本地 200ms
  那种就不吵了）；
- 单引擎但走网络（在线 OCR）同样提前开窗 + 显示状态 —— 以前那几秒也是纯干等。

### 3. 举一反三：耗时环节统一提示

- 新增统一入口 `ui_say(msg, ms)`：**日志 + 右下角提示窗**（和「已使用：xxx」同一张卡片，
  样式/时长天然一致）。以前每个功能各写一套：OCR 发窗口事件、识图只发设置面板、
  二维码只写日志 —— 设置页没开就等于没有任何反馈。
- **识图**：开跑时「识图：正在上传并打开 N 个站点…」，结束/失败也走同一个提示窗
  （`img_tell` 现在双投：设置面板 + 右下角）。
- **二维码**：截图/解码失败不再只写日志，直接弹「二维码：截图失败，再框一次试试」。
- **翻译**：翻译窗里的"翻译中…"占位和各引擎分框本来就有，本轮核对后**不需要改**
  （口径已经和 OCR 一致：等着的时候看得见在等）。

## 验证

- `cargo test --release`：**416 通过 / 0 失败 / 2 忽略**
- 拖拽（CDP 真实输入）：按下 160ms 时 `gridPress=0`；560ms 时幽灵内容 = 被按的那一项
  文字、`display:flex`（正确套用格子样式）、父节点 = `#engines`；拖动中 `cur` 0→2、
  幽灵 x 跟随指针（257 @ 指针 271）；松手后顺序 `本地识别, 微信截图, 章鱼速贴快捷…`
  且 `grid_config` 同序
- OCR 多引擎（windows + 硅基流动）：状态条依次出现
  `正在识别 0/2 · 193ms | 本地识别 失败 | 硅基流动 识别中` → 结束态
  `识别结束 · 1 家成功、1 家失败/跳过 | 本地识别 失败 | 硅基流动 908ms`
- 识图/二维码：`ui_say` 走同一张提示卡，日志里能看到 `ui: …` 一行

## 升级说明

配置结构没变，替换 exe 即可。

---

## v2.13.2 — 2026-11-01

把"拖拽换位"做成真正的**跟手拖拽**：被按住的那一格拎起来跟着指针走，其余格子实时让位，
松手平滑落位；长按本身就等于"进入编辑"，不用先点 ✏️。

### 1. 被拖的格子跟着指针走（抬起的手感）

长按成立时把那一格**克隆一份**挂到 `.stage` 里（`.qs-gghost`，`position:fixed`），
之后只改 `transform` 跟指针（rAF 合帧、合成层动画，不重排）：

- 放大到 1.06、投影加深（`0 14px 28px rgba(0,0,0,.28)`）、z-index 999、`pointer-events:none`；
- 抓取点按**按下时在格子内的相对位置**算偏移，不会出现"手指一按格子就跳到指针中心"；
- 原格子变成**槽位** `.qs-gph`：内容隐藏、只剩强调色虚线框 —— 它表示"松手会落在哪"。

### 2. 其余项实时让位 + 平滑过渡

槽位（那个空出来的格子）在文档流里被搬到插入点，其余格子随之自动重排；
每次搬动前后各量一遍兄弟格子的位置，用 **FLIP**（反向位移 + 150ms 补间）把
"跳变"补成滑动。拖动期间统一关掉格子自身的 CSS `transition`，避免两套动画互相抢
（那是"追着跑、抖一下"的来源）。

### 3. 长按即自动进入编辑模式

只读态下**长按任意一格 380ms** → 自动进编辑并直接开始拖拽，不再依赖 ✏️ 按钮。
"误触发"的防线有三条：

- 380ms 阈值（不是按下就生效）；
- 长按成立前移动超过 8px 就取消（想点击、想划动都不会误判）；
- 进入编辑态时**不重画**（重画会把被按住的那颗换掉，拖拽当场断），拖完才重画，
  这时编辑态的 × 才补上。

### 4. 松手平滑归位并落库

幽灵从指针处补间到槽位（transform + opacity 150ms，不动布局），落定后移除幽灵、
恢复槽位内容，再 `set_grid_items` 写回顺序；数据**先写**、动画只是表现层，
所以松手瞬间即使动画卡一下也不会丢顺序。顺序没变时不动数据，只归位。

### 触屏 / 鼠标一致

全程 Pointer Events + `.qs-gcell{touch-action:none}`：触摸按下拖动时不会被系统
当成滚动/长按菜单抢走，`pointercancel`（来电、手势返回）会干净地清掉幽灵与槽位。

## 验证

- `cargo test --release`：**416 通过 / 0 失败 / 2 忽略**
- 鼠标（CDP 真实输入事件）：只读态短按 → 不进编辑、点击照常派发；
  长按 600ms → `edit=true`、`.qs-gghost` 出现（scale 1.06 / z 999 / pointer-events none）、
  `.qs-gph` 占位（内容 `visibility:hidden`、仍占 87px 宽）；
  拖到第 3 格 → 幽灵位置随指针移动（31,61 → 225,61）、槽位 index=2；
  松手 → 幽灵与槽位清除、顺序变为 `微信截图, 章鱼速贴快捷输入, …`、`grid_config` 同序、
  提示「已把「章鱼速贴快捷输入」移到第 3 格」
- 触摸（`Input.dispatchTouchEvent`）：同一套流程，让位动画抓到 2 次补间、结果一致
- 视觉断言：槽位边框 `dashed rgb(59,125,255)`、底色 `color(srgb .231 .490 1 / .14)`
  （和边框同一个强调色，不再是"蓝框青底"）

---

## v2.13.1 — 2026-11-01

两个问题：**「绑定模型的格子」在横条上根本用不了**（多选模型"没生效"的真凶之一），
以及**编辑态不能调整顺序**。

### 1. 多选模型/绑定模型在横条上是断的（四道判据都漏了）

`@ocr:baidu`、`@ocr:a+b`、`@img:<id>`、`@trans:<id>` 这类"绑定具体模型的格子"
在**网格页**一直能用，但在**横条**上一路被拦，四道判据各断一次：

| 环节 | 症状 |
|---|---|
| 后端准入 `toggle_bar_engine_impl` | 设置页「加到横条」**点了没反应**（被当不认识的引擎静默拒掉） |
| 后端归一 `is_bar_sentinel` | 硬写进配置的，下次读配置被当孤儿**删掉**（加了、重启没了） |
| 前端筛选 `barList()` | 配置里有，但被"必须是认识的名字"筛掉 → **横条上画不出来** |
| 前端渲染 `renderBar` | 掉进"普通引擎"分支 → 点下去发 `open_search(engine="@ocr:baidu")`，后端拒 → **点了没反应** |

修法：四处统一到一个判据 —— 后端 `config::is_model_sentinel()`，前端
`qsIsBoundModel()`。横条上画出来的是一颗**功能格子**（图标和网格里同一张），
点它走和网格**同一个** `runGridFunc`（绑定 id 一路传到 `ocr_start/trans_start/img_start`）。
另外绑定格子跟着**各自功能的总开关**隐藏（关了 OCR 就不显示 `@ocr:*`）。

### 2. 编辑态：长按选中 → 拖动换位 → 松手落库

编辑模式原来只能"加 / 移出"，不能调顺序（设置页的列表可以拖，网格里不行）。
现在：

- **按住 420ms** → 该格被**选中**（实线强调描边 + 淡底 + 抓手光标），松手不动只是选中；
- 选中后继续拖动 → 经过的格子出现"落到这里"的高亮；
- **松手** → 把这一项移到目标位置，`set_grid_items` 立刻落库，重画并提示
  「已把「X」移到第 N 格」；选中态跟到新位置；
- 短按（<420ms）不会误触发——仍然只是"编辑中，先退出编辑"的提示；
- 选中态下再按住同一格可以**立刻**拖动（不用再等长按）；
- 退出编辑 / 切页 / 关网格都会清掉选中与拖动状态。

## 验证

- `cargo test --release`：**416 通过 / 0 失败 / 2 忽略**
  （新增：`bound_model_sentinels_are_bar_members` —— 判据 + 不再被归一剪掉；
  横条准入那条测试补了 `@ocr:baidu` / `@ocr:a+b` / `@img:` / `@trans:` 与畸形哨兵）
- 横条：`toggle_bar_engine('@ocr:windows+siliconflow')` → 配置里有；
  横条上出现一格，标题「本地识别 + 硅基流动（这一格同时跑这 2 家）」
- 网格编辑态（真实鼠标事件）：短按顺序不变；长按 → `gridDrag.active=true` 且出现选中态；
  拖到第二格 → 顺序变成 `微信截图, 章鱼速贴快捷输入, …`，`grid_config` 读到同一顺序，
  提示「已把「章鱼速贴快捷输入」移到第 2 格」

## 升级说明

配置结构没变，替换 exe 即可。之前加到横条上的 OCR/识图/翻译模型格子
（如果配置里还留着）升级后会**自己出现并可用**。

---

## v2.13.0 — 2026-11-01

两件事：**编辑态点格子不再误触发功能**，以及**一格可以选择多家识别模型并行跑**。

### 1. 网格页编辑态：点项目不再执行功能

**现象**：进编辑后点任何一格，都会直接打开它（搜索 / OCR / 翻译 / 打开网址），
用户只想调整内容，却被弹出一堆窗口。

**修法**：点击派发处加一道闸（`gridCellClick`）—— 编辑态下**一律不执行**，
只提示「编辑中：点 ✏️ 退出编辑后再打开」。编辑态里仍然能做的只有两件：
点空格子添加、点格子右上角 × 移出。顺手把编辑态的光标改成箭头（有内容的格子），
免得看起来还能点。

### 2. 「添加到这一格」里的默认 OCR / 识图 / 翻译，支持多选并行

原来的模型分组只有"每家一条"（`@ocr:baidu`）—— 一格只能绑**一家**，而
"同时识别"那套多引擎能力只对横条那个入口生效。

现在每个模型分组最前面两条是：

| 条目 | 加进去的格子 | 行为 |
|---|---|---|
| `文字识别 · 默认（跟随设置）` | `@ocr` | 跑设置里「同时识别」勾的那几家，**和横条点 OCR 完全一致** |
| `文字识别 · 多选模型（并行）…` | `@ocr:a+b` | 勾几家跑几家，结果窗每家一段；这一格固定用这几家，不随设置漂移 |
| 下面各家 | `@ocr:baidu` | 固定用这一家（原有行为） |

多选视图里：点行勾选/取消，底部显示「已选 N 家」+「加到格子 / 返回」，
Esc 先退回列表（不是把整条横条关掉），搜索框与过滤胶囊在这一屏自动收起。

识图与翻译**同一个限制也一并修掉**：

- 识图：`@img:a+b` → 只开这几家标签页（顺序 = 勾选顺序）。顺带修掉一个老 bug ——
  以前 `@img:<id>` 这种格子**根本不看绑定**，永远按设置里勾的全开；
- 翻译：`@trans:a+b` → 只翻这几家，一个引擎一个文本框（并行出译文）。

### 3. 后端支撑

- 绑定格式从"单个 id"扩展成 `a+b`（有序、去重、最多 6 家；识图按标签页上限）；
- `set_ocr_force_engine` / `set_trans_force_engine` / 新增的 `set_img_force_engines`
  走**同一个拆解函数** `split_model_ids`，不认识 / 重复 / 空白一律剔掉；
- OCR 计划、翻译计划、识图计划三处都改成"绑定了就只跑绑定的这几家"；
- 横条 / 托盘 / 设置页那条入口仍然**不绑定**，先清空绑定再用全局设置 ——
  在网格里点过"只跑本地+百度"之后，横条点 OCR 不会被它带跑偏。

## 验证

- `cargo test --release`：**415 通过 / 0 失败 / 2 忽略**（新增：多绑定名单与顺序、
  识图绑定保序、`split_model_ids` 清洗）
- 编辑态：点 3 个格子 → **零派发**，提示「编辑中：点 ✏️ 退出编辑后再打开」；
  退出编辑再点 → 正常派发；编辑态点空格子仍能打开添加面板
- 多选：勾「本地识别 + 百度云」→ 网格出现 `@ocr:windows+baidu`，格子显示
  「本地识别 + 百度云」，点它日志 `ocr: 本轮强制引擎 = windows + baidu`
- 识图：`img_start({engines:'yandex+saucenao'})` → 日志
  `img: 本轮绑定引擎 = yandex + saucenao`
- 翻译：`trans_start({engine:'baidu+google'})` → 日志
  `trans: 本轮强制引擎 = baidu + google`，翻译窗按两家出结果
- 设置页：这一行的说明变成「框选屏幕 → 识别文字（同时用 本地识别、百度云，各出一份结果）」
  （顺手修掉同 id 不同模型名互相覆盖的问题：OCR 的 baidu 是「百度云」，
  翻译的 baidu 是「百度翻译」）

## 升级说明

配置结构没变，替换 exe 即可。已有网格里的 `@ocr:<id>` / `@img:<id>` / `@trans:<id>`
行为不变（仍是固定那一家）；想要多选，去网格页点空格子 → 选对应分组的
「多选模型（并行）…」。

---

## v2.12.6 — 2026-11-01

三个"明明没做这件事，它却发生了"的问题：**没选中文字也弹横条**、
**Ctrl+C 被网格页抢走**、**唤出键只能手打不能录**。

### 1. 没选中文字也弹横条

**现象**：拖滚动条、拖画布、拖图片、在空白处拖一下 —— 屏幕上冒出一条空横条。

**根因**：弹条判断的顺序错了。v2.10 为了让浏览器里的"选中就弹"能出现，
把**拖选**这一支从「划选没取到文字就不弹」这个开关下面放了出来：
拖选 + 三条取词通道都没拿到文字 → 照样弹一条空条，弹完再复制补字。
于是"任何一次拖动"都等于"弹一条空横条"。

**修法**：改成**先确认选区，再弹条**（`confirm_selection_text`）：

| 情况 | 行为 |
|---|---|
| 编辑控件 / UIA 直接读到文字 | 立刻弹（不变，绝大多数输入框走这条） |
| 读不到 → 模拟 Ctrl+C 拿到文字 | 弹（浏览器、自绘 UI） |
| 复制也没有 → 屏幕识别认出字 | 弹（微信 4.x 这类忽略合成按键的客户端） |
| 都没拿到 | **不弹**，日志写一句为什么 |
| 点击（没有拖动） | 不弹（不变） |

顺序变了，代价没变：以前是"先弹空条 → 再复制补字"，复制本来就发生在每一次
没文字的拖选上；现在只是把它挪到弹条**之前**，剪贴板的快照/还原逻辑一字未动
（真机探针复验：拖选取词后剪贴板内容原样还在）。

顺手堵了一个老坑：**终端里不再模拟 Ctrl+C**（`is_console_window`）——
控制台里 Ctrl+C 是中断信号，没有选区时按下去会把用户正在跑的编译/脚本打断，
那里改走"看屏幕"。开关 `bar_need_text` 关掉时仍回到"无论如何都弹"的老行为。

### 2. Ctrl+C 不再唤出网格页

**现象**：在任何一个软件里按 Ctrl+C 想复制，网格页都会盖上来。

**根因**：网格页的**默认唤醒键就是 Ctrl+C**，而且钩子里还留着一条"最近 600ms
见过 Ctrl 也算命中"的宽松兜底 —— 两个叠加，等于把系统复制废掉。

**修法**：
- 默认键改成 **`ctrl+shift+g`**（G = grid），老配置里的 `ctrl+c` 在**读配置时**
  自动迁移（`migrate_legacy_grid_hotkey`），日志留痕；
- `set_grid_hotkey` **拒收 ctrl+c**（报错话术说明"它是系统复制"），
  备份导入、云端恢复走同一判据 `config::grid_hotkey_allowed`；
- 删掉宽松兜底，钩子改成**存什么就认什么**的严格匹配；
- 设置页里按 Ctrl+C 也不会再弹网格页（页面那条快捷键监听同样按新默认值走）。

### 3. 唤出键改成"录制"

原来是一个纯文本框，让用户手打 `ctrl+shift+g`：要记住键名写法、容易和收藏夹
的组合撞车、撞了还得回头改文本再点保存。现在和「收藏夹唤起键」「快捷键引擎」
同一套交互：

- 点「录制」→ **下一个组合键就是答案**，录完立刻生效（不用再点保存）；
- Esc / 点别处 / 窗口失焦退出录制；
- 必须带一个 Ctrl / Alt / Shift / Win（后端同口径，否则打字就会触发）；
- 录到 Ctrl+C 当场拒收并说明原因；
- 旁边多了「恢复默认」（一键回 `ctrl+shift+g`）。

「快捷键自检」一并挪到这一行，并把 `ctrl+c` 冲突也纳入自检输出。

---

## v2.12.5 — 2026-11-01

「二维码生成」的入口改造：**设置页只留配置，生成只有横条 / 网格两条路**。

### 1. 设置页不再有任何"能直接生成"的东西

原来的「附加功能 → 二维码 → 生成」是一页**完整的生成器**：输入框 +
「读取选中内容」+「生成二维码」+「清空」+ 结果画布 + 「复制内容」。于是同一个功能
有两条触发路径（设置页里点一下 / 横条上点一下），而两者拿到的文字**并不相同**
（设置页是自己输入或读剪贴板，横条拿的是"唤出时抓到的那段选区"），迟早分叉。

现在这一页只剩**配置**：

| 保留 | 删除 |
|---|---|
| 说明文字（告诉用户生成在哪儿触发） | 输入框 `#qrMakeText` |
| `＋ 加到横条 / ＋ 加到网格页`（配置按钮） | 「读取选中内容」「生成二维码」「清空」 |
| 状态提示（已在横条 / 已在网格页） | 结果画布 `#qrMakeCanvas`、结果卡 `#qrOutCard` |
| | 「复制内容」按钮 |

连带清理：`settings.html` 不再引 `vendor/qrcode*.js`（21KB，只有 `qrgen.html` 用）；
`settings.js` 里 `qrMakeDraw / qrMakeGo / qrPickSelection / qrMakeSay / syncQrMakeCount /
selectionchange 缓存 / 全部按钮绑定` 整块删除；`settings.css` 里 `.qract / .qrout /
.qrout-text / .hint.ok|.warn` 一并删掉（不留死样式让人抄回去）。

结果：设置页里既没有按钮、也没有输入框、也没有全局快捷键或回车之类的隐式触发。

### 2. 锁屏期间不许生成（权限闸）

`qrgen_show`（横条 / 网格两个入口共同的后端命令）补上和 `qr_start` / `ocr_start`
同一道闸：`app_locked()` 时只把锁屏窗拉到前台，不生成。否则"锁着屏还能把剪贴板
内容变成二维码弹出来"，启动密码就白设了。

### 3. 改造后的入口清单（唯一的两条触发路径）

| # | 入口 | 位置 | 触发方式 | 可见性 | 约束 |
|---|---|---|---|---|---|
| 1 | 横条格 `@qrmake` | 横条引擎图标那一排 | 点一下 → `qrgen_show(currentText)` | 仅当 `@qrmake` 在 `bar_list` 里（默认不加，用户显式添加后可见） | 锁屏 / 应用黑名单生效时不弹；`currentText` 为空退到剪贴板 |
| 2 | 网格格 `@qrmake` | 网格页（含按应用指定的网格页） | 点格子 → 收网格 → `qrgen_show(currentText)` | 仅当 `@qrmake` 在该网格页的 `items` 里 | 同上 |
| 3 | 设置页两颗按钮 | 附加功能 → 二维码 → 生成 | **只改配置**（加/减上面两处） | 始终可见 | 不生成、不打开窗口 |

层级关系：设置页（配置层）→ 写入 `bar_list` / 网格 `items` → 横条 / 网格（触发层）
→ `qrgen` 弹窗（结果层）→ 复制内容。**没有跨层捷径**：结果层只能由触发层进入。

### 验证（真机，CDP 驱动真实命令）

```
生成页按钮      ["解析","生成","− 从横条移除","− 从网格页移除"]   ← 只剩切换与配置
触发件残留      textarea/canvas/btnMake/btnPick/btnCopy/outCard 全为 false
                typeof qrcode === "undefined"，qrMakeGo / qrPickSelection 均未定义
配置按钮       移除横条 → barList 不含 @qrmake；加回 → 含
               移除网格 → 该页 items 不含；加回 → 含（gridItemsNow 实测）
横条入口       点 [data-qrmake] → qrgen 弹窗，内容 = currentText（8 字）
网格入口       点格子 → qrgen 弹窗，内容 = currentText（8 字）
解析页         未改：仍在，按钮同为两颗入口配置
```

`cargo test --release`：412 通过 / 0 失败 / 2 忽略。

## v2.12.4 — 2026-11-01

横条外观预览里二维码图标变成**两个 "q"**，以及横条/预览/附加功能三处图标不一致。

### 1. 为什么是"两个 q"：第四份内置功能清单又漏了二维码

`ui/settings.js` 的 `barItemIcon()` 里有一串**逐个枚举**：

```js
if (name === QS_OCR)   return qsOcrIconNode();
if (name === QS_IMG)   ...
if (name === QS_TRANS) ...
if (name === QS_WRAP || qsTextOpId(name) !== null) ...
return iconNode(name, size);      // ← @qr / @qrmake 落到这里
```

`@qr` / `@qrmake` 不在枚举里，于是走到 `iconNode()` 末尾的字母徽标分支：
取名字里第一个字母数字 → `q`。两个功能都是 q 开头 → 预览里就是**两个一模一样的 "q"**
（「横条外观预览」和「引擎页的横条上的引擎列表」都调这个函数，所以两处都是 q）。

这和 v2.12.3 修的是同一类问题（那次数的是"名字"和"网格图标"两处清单），
只是**又漏了"横条图标"这一处** —— 说明"按地方各写一份清单"这个做法本身有问题。

**修法（堵死这一类）：把判断收进唯一的图标总闸。**

- `iconNode()` 开头新增一条：`qsIsFuncSentinel(name)` → 直接 `qsFuncIcon(name)`。
  它是设置页画图标的总闸（横条列表 / 外观预览 / 网格条目 / 添加内容选板 /
  内置功能格子最后都落到它），以后新增功能只要登记进 `QS_FUNC_BASES`，
  **五个地方同时生效**，不需要谁再去加分支。
- `barItemIcon()` 里那串枚举**整段删掉**，改为 `return iconNode(name, size)`。
- `bar.js` 的 `buildIconInner()`（横条 / 网格画真身的地方）也补了同一道闸，
  防止以后新功能在横条上又变成字母徽标。
- 顺带统一：`qsFuncIcon()` 的自定义图标分支补上 `qsApplyOpticalScale`，
  否则同一个自定义图标在横条（走节点函数）是放大过的、在网格/设置是小一号的。

### 2. 顺带修掉的同类小问题

- 外观预览格子的 `title`（鼠标悬停）原来兜底用原始 `name`，会显示 `@qr`
  这种内部代号 —— 改走 `qsSentinelLabel()`。

### 验证（真机，CDP：四处图标的**规范化 outerHTML 逐字符比对**）

```
预览(解析) == 列表(解析)        true
预览(生成) == 列表(生成)        true
预览(解析) == 真横条(解析)      true
预览(生成) == 真横条(生成)      true
预览(解析) == 附加功能子项      true
解析图标 527 字符 / 生成图标 618 字符（两张图不同：空心定位角 vs 实心块+加号）
```

预览 / 列表里两格的形态：`{kind:"svg", fill:"-"}`（解析，空心）与
`{kind:"svg", fill:"#16A34A"}`（生成，实心绿），不再出现 `.letter` 徽标。

`cargo test --release`：412 通过 / 0 失败 / 2 忽略。

## v2.12.3 — 2026-11-01

两处显示问题：设置页把**内部代号**（`@qr` / `@qrmake`）当功能名露了出来，
以及网格页**实时预览**里二维码那两格没有图标（画成了字母徽标「Q」）。

### 1. 界面上不再出现任何内部代号（`@qr` / `@qrmake` / `@ocr:xxx` …）

**根因：同一个「哪些哨兵算内置功能」的清单在 settings.js 里被硬编码了**三份**，
而且互不同步：**

| 位置 | 原来 | 症状 |
|---|---|---|
| `renderBarList`（横条上的引擎列表） | 逐个枚举 `@wrap/@ocr/@img/@trans/…` | 新加的 `@qr`、`@qrmake` 不在名单 → 直接显示 `@qr` |
| `gridItemIcon`（网格条目行图标） | 内联数组 `['@ocr','@trans','@img','@wrap','@txt']` | 二维码两行画成字母徽标「Q」 |
| `gridPreviewItems`（实时预览图标） | `PREVIEW_FUNC_SENTINELS` 四元组 | 预览里同样没有二维码图标 |

另外 `renderGridItems` 还**故意**把原始名当"对照"小字挂在正式名后面
（`二维码 @qr`），这也是暴露代号。

**修法（统一成一个注册表）**：shared.js 新增
`QS_FUNC_BASES` + `qsIsFuncSentinel()` + `qsSentinelLabel()`：

- `QS_FUNC_BASES` 是**唯一**的内置功能清单，新增功能只改这里 + `FIXED` 名称表；
- `qsIsFuncSentinel()` 供图标判断用（三处白名单全部改调它，不再各写一份）；
- `qsSentinelLabel()` 负责"哨兵 → 正式名"，**拿不到正式名时绝不回退成代号**，
  统一显示「未命名功能」并写一条日志（只报一次），这样漏登记会被立刻发现；
- 横条列表 / 网格条目行 / 实时预览 / 添加内容选板 / 横条网格格子，全部改走这套；
- 删掉网格条目行后面那串原始名对照。

顺带把「网格条目行」里二维码两条缺失的说明补上（OCR / 识图 / 翻译都有，它俩空着）。

**防回归**：调试构建（`CONF.debug`）打开设置时会跑一次 `qsScanSentinelLeak()`，
扫可见文本里像 `@xxx` 的片段并写日志 —— 这类问题不报错、不崩，肉眼很容易漏。

### 2. 实时预览里没有二维码图标

**根因**就是上表第三行：预览的图标分支只认四个硬编码哨兵，其余落到
`iconNode()` 的字母徽标分支（`@qr` → 取第一个字母 → 「Q」）。

**修法**：判据换成 `qsIsFuncSentinel()`，图标仍由 `qsFuncIcon()` 画（和横条上那颗
同一份实现），所以预览 / 真网格 / 横条三处现在是同一张图；标签同样走
`qsSentinelLabel()`。绑定状态变化后仍由 `toggleAddTo → pushGridPreview()` 推送，
预览立刻跟着变。

### 验证（真机，CDP 驱动真实命令）

```
引擎页·横条列表   [... ,"包裹符号","二维码","二维码生成", ...]      无 @ 开头的文本
网格条目行       ["二维码 框选屏幕上的二维码 → 解出…","二维码生成 把当前选中的…"]
实时预览         {l:"二维码", svg:true, 首个 rect fill:"-"}          ← 空心（解析）
                 {l:"二维码生成", svg:true, 首个 rect fill:"#16A34A"} ← 实心绿（生成）
添加内容选板     [["@ocr","文字识别"],…,["@qr","二维码"],["@qrmake","二维码生成"]]
移除「生成」绑定  预览里该格消失、网格条目行同步少一行（按钮回到「＋ 加到网格页」）
代号泄漏巡检      []
```

`cargo test --release`：412 通过 / 0 失败 / 2 忽略。

## v2.12.2 — 2026-11-01

设置页默认选中态修复、「二维码」拆成**解析 / 生成**两个子功能，以及二维码生成
在**横条**和**网格页**上的独立入口（含弹出窗口与复制反馈）。

### 1. 打开设置时「通用」没有选中态

**现象**：点开设置，左侧目录**一项都没高亮**，内容区虽然显示的是通用那几页，
但用户第一眼不知道自己在哪。

**根因**：`boot()` 里从头到尾**没有调用过 `showPane`**。HTML 里只有
`data-pane="general"` 没写 `hidden`，所以内容区碰巧是对的；而 `.on` 这个高亮
类是 `showPane` 里才加的 —— 于是"内容对、菜单全灰"，切换之后才恢复正常。

**修法**：`boot()` 开头（`bindTabs()` 之后）先 `showPane('general')`。放在最前面
是刻意的：此刻 CONF 还没到，`afterShow('general')` 只做显隐相关的活；而且它必须
早于 `qs://goto-tab` 落位 —— 那个事件是 60ms 一轮补发的，从别处带分页进来时
（例如"没配密钥 → 跳到 OCR 页"）它会把我们这页切走，顺序正好对。

**验证**：全新打开 `on=["general"]` / `panes=["general"]`；逐个点九个分页，
`高亮 === 内容` 全部一致；带 `tab=grid` 打开仍然落在网格页。

### 2. 「二维码」分成 解析 / 生成

- 入口（附加功能子项）由「二维码解析」更名为**「二维码」**；
- 页内用与 OCR / 翻译同一套 `.seg` 分段控件分成 **解析** 与 **生成**，选中态
  走 `.on` + `aria-selected`，卡片按 `data-qrsub` 互斥显隐（同一时刻只有一组）；
- **解析**：能力一字未改（冻屏框选 → 结果窗 → 打开/复制/搜索/重框）；
- **生成**：
  · 文本框 + 「读取选中内容」（优先取页面上选中的文字，取不到退到剪贴板）、
    「生成二维码」、「清空」；
  · 点生成 → 本机画成二维码（qrcode-generator，随包内嵌，不联网），
    下方给出「复制内容」，复制成功有绿色反馈；
  · **空内容不生成**，只给一句明确提示；
  · 内容过长（超出单张二维码容量）给"太长"提示，不出半张图；
  · 状态行三态：默认灰 / 成功绿 / 提醒红。

### 3. 横条与网格新增「二维码生成」（`@qrmake`）

- **入口位置**：横条上按 `bar_list` 的顺序排在引擎图标那一排（和解析那格并排）；
  网格页里是一格（标签「二维码生成」）；设置页「生成」卡片下也有
  「＋ 加到横条 / ＋ 加到网格页」两颗按钮。
- **图标区别**（一眼可分，缩到 15px 也成立）：
  · 解析：三只**空心**定位角（青 #0E7490）+ 琥珀数据点；
  · 生成：三块**实心**方块（绿 #16A34A）+ 一个**加号**。
  形状（空心/实心 + 加号）和配色（青+琥珀/绿）两条线同时区分，不只靠颜色。
- **点击行为**：拿唤出横条/网格时抓到的那段选区（`currentText`）→ 弹
  `qrgen` 小窗（440×560）显示二维码 + 内容 + 「复制内容」；
  选区为空时后端退到剪贴板；两边都空则窗口显示"没有读到选中的文字"并禁用复制。
- **复制反馈**：点复制 → 按钮变「已复制 ✓」（绿底）、顶部状态条变「已复制」、
  状态行写"内容已复制到剪贴板（N 字）"，1.6 秒后恢复。
- 窗口支持 Esc 关闭、Ctrl+C 复制；复用同一个窗口（再点一次生成只换内容不重建）。

### 验证（真机，CDP 驱动真实命令）

```
设置首屏        on=["general"]  panes=["general"]  （9 个分页逐一 PASS）
二维码子页      解析:on  生成:off   卡片互斥（parse 两张 / make 一张）
空内容生成      note="还没有内容…"  warn  结果卡 hidden
填内容生成      canvas 410×410  扫码回读 === 原文  复制 → 剪贴板一致
超长(2200 字)   note="内容太长…"  warn  结果卡 hidden
横条点生成      窗口弹出 → 内容="…from-bar?x=1" → 扫码回读一致
                复制按钮="已复制 ✓"(.done)  剪贴板="…from-bar?x=1"
网格点生成      标签 ["二维码生成","二维码"]  点后窗口内容="网格里选中的中文内容"
空选区+空剪贴板  badge="没有内容"  empty 可见  box 隐藏  复制禁用
```

`cargo test --release`：**412 通过 / 0 失败 / 2 忽略**（新增 1 条哨兵单测）。

## v2.12.1 — 2026-11-01

二维码解析的四项修正（其中一项是用户直接反馈的显示错误），全局核查后一起发了。

### 1. 解析成功时也显示"未识别原因"（用户反馈）

**现象**：结果页明明解析成功了，正文下面仍然挂着一整块"没认出二维码 / 常见原因 /
三条排查建议"。

**根因**：`.empty { display: flex; }` 用**作者样式**写了 `display`，而 `hidden`
属性只能靠浏览器默认样式表里的 `display: none` 生效 —— 作者样式优先级更高，
于是 `el.hidden = true` **根本藏不住它**。`showEmpty()` 里那段"失败说明"因此
永远可见，只是成功时被正文压在下面，看起来像"附带说明"。

**修法**：补一条 `.empty[hidden] { display: none; }`（权重高于 `.empty`，不必
`!important`）。**影响范围**：只这一页，成功/失败两态现在互斥。

**验证**（CDP 直接读计算样式）：
```
成功态: emptyHidden=true  emptyDisplay=none  textDisplay=block
失败态: emptyHidden=false emptyDisplay=flex  textDisplay=none
```

### 2. 上一轮的结果窗会挡住下一次框选

**现象**：结果窗开着时再点一次「二维码解析」，框住了二维码却提示没认出来。

**根因**：结果窗是 760×600 的普通窗口，很可能正好压住要框的内容；而遮罩背后是
**冻结的屏幕**、紧接着的截图又是从**实时屏幕**取的 —— 两处都会把它自己截进去。

**修法**：`qr_start_flow` 先把已显示的结果窗 `hide()`（不是关掉，这一轮结束
`open_qr_window` 会重新 show），再拉遮罩。日志留痕：
`qr: 先隐藏上一轮的结果窗，避免挡住这次框选`。

### 3. 结果窗不跟随应用主题

**现象**：设置里选了「强制亮色」，系统是深色时，二维码结果窗仍是深色。

**根因**：这个新页面没引 `shared.js` —— 统一主题引导在那里面（把配置里的 `theme`
写到 `<html data-theme>`）。ocr / 翻译 / 图标编辑器都因为同一份引导才一致。

**修法**：补上 `<script src="shared.js"></script>`（只为首屏定色，不改动别的）。
**验证**：强制深色时 `html[data-theme]="dark"`、`body` 背景 `rgb(23,24,28)`。

### 4. 轮询取图重复编码（性能）

**现象**：结果页 boot 时最多轮询 12 次要图，每次都会把整张截图重新 base64。

**修法**：裁图那一刻编码一次并缓存（`QR_LAST_URL`），`qr_take_image` 直接返回
缓存串；关窗时与 PNG 一起清空。4K 全屏截图约 8MB，省下的是十几次多余的编码
和十几份大字符串。

## v2.12.0 — 2026-10-31

新增**二维码解析**（附加功能里），入口可固定到横条工具栏或网格页；交互与现有
「文字识别」完全一致：冻屏 → 框选 → 结果窗 → 处理动作。

### 1. 怎么用

- 设置 → 附加功能 → **二维码解析**：两颗按钮「＋ 加到横条」「＋ 加到网格页」，
  点一次加、再点一次移除（和「智能直达」那两颗同一套语义）。
- 横条上那一格 / 网格页那一格，点下去就是**先冻结当前画面**，再拖框选二维码。
- 结果窗给出：解出来的内容（链接 / 纯文本）、框选到的截图，以及
  **在浏览器打开**（仅链接）、**复制链接**、**搜索这段内容**、**重新框选**、**关闭**。
- 解码在本机完成（jsQR，内嵌在 exe 里），**不联网、不上传**，断网也能用。

### 2. 与 OCR 一致的地方（刻意复用，不另起一套）

| 环节 | 做法 |
|---|---|
| 框选遮罩 | 同一个窗口 `region.html`，只是 `?mode=qr` → 调 `qr_region` |
| 冻屏、拖框、Esc / 右键取消、6 秒看门狗 | 一行没改，全部沿用 |
| 结果窗"先隐藏、等页面首帧再显示" | 同 `ocr_ready` 那条规矩（避免黑框） |
| 截图 | 同一个 `win::grab_region`（物理像素，dpr 在 Rust 侧换算） |
| 入口哨兵 | `@qr`，和 `@ocr` / `@img` / `@trans` 一样：能进 bar_list、能进网格、能换图标、能移出 |

### 3. 异常与边界

- **认不出**：结果窗不留白屏 —— 显示"没认出二维码"+"常见原因（太小 / 模糊 / 反光 /
  只框到一部分）"+ 一颗「重新框选」，不用关窗重来；
- **贴边框选**：解码前统一补一圈白边（静区）—— 规范要求四周至少 4 个模块的留白，
  而用户框选几乎总是贴着码画，缺静区会让解码器直接失败（实测就是这么挂的）；
- **码小 / 反色**：依次尝试 1x / 2x / 3x 放大与两次反色，共 5 档；
- **链接没写协议**（`www.xxx.com/a`）：打开前自动补 `https://`，避免被当成本地路径；
- **内容是纯文本**（不是链接）：只留「复制内容」「搜索这段内容」，
  「在浏览器打开」自动禁用，按钮文案也跟着变。

### 4. 验证（真机，CDP 驱动真实命令）

```
qr_start → region.html?mode=qr 出现
qr_region(整屏) → qr.html: badge=解析成功  text=https://example.com/hello?from=qr  kind=这是一个链接
点「复制链接」→ 剪贴板 = https://example.com/hello?from=qr，提示「已复制」
框一块空白 → badge=未识别到二维码  空态可见=true  打开/复制/搜索 全部 disabled
点「重新框选」→ region.html?mode=qr 再次出现
设置页点「＋ 加到横条」→ barList 含 @qr，横条画出 [data-qr]，点它 → 遮罩出现
网格格子标签「二维码解析」，点它 → 遮罩出现
```

## v2.11.9 — 2026-10-31

「关于」页的**版本更新时间**补上了 —— 这一行以前永远是"未知"。

### 根因：没人往构建脚本里注入 `QS_BUILD_STAMP`

```rust
pub const BUILT_AT: &str = match option_env!("QS_BUILD_STAMP") { Some(s) => s, None => "未知" };
```

`config.rs` 一直在等这个编译期变量，`build.rs` 的注释里也写着"由 build.rs 算出并注入"，
但**实际那几行代码从来没写过**（`grep cargo:rustc-env build.rs` 是空的）。所以
`BUILT_AT` 恒为"未知"，关于页那一行也就恒为"未知"。

### 修法

- `build.rs` 每次构建算出**当下本地时间**（东八区，`yyyy-MM-dd HH:mm:ss`，
  自带 `civil_from_days` 换算，不引第三方日期库）并注入 `QS_BUILD_STAMP`；
- 发版那一步再用 `QS_BUILD_STAMP="$(date '+%Y-%m-%d %H:%M:%S')"` 显式钉一次，
  保证显示的就是**发版那一刻**（并靠 `rerun-if-env-changed` 立刻生效）；
- 不用 exe 的 mtime：复制 / 解压 / 杀软重写都会改它，显示的就不是发版时间了。

### 验证

```
$ grep -a -o "2026-..-.. ..:..:.." target/release/QuickAchieve.exe
2026-10-31 21:57:54
```

关于页随之显示：当前版本 `v2.11.9` / 版本更新时间 `2026-10-31 21:57:54`。

## v2.11.8 — 2026-10-31

**「默认以管理员身份运行」这个开关一直是死的** —— 这才是微信里两个功能都不工作的
最终原因（v2.11.7 只挡住了"配置被云端翻回"，没发现构建层面就把它钉死了）。

### 根因：`QS_LITE_PORTABLE = true` 把提权钉死在编译期

```rust
pub const QS_LITE_PORTABLE: bool = true;   // 便携测试版硬开关
...
let elevate_wanted = config::load().auto_elevate && !QS_LITE_PORTABLE;  // ← 永远 false
```

- 这个常量原本是为了让**便携测试副本**不抢占正式版的互斥体、不改开机自启，
  但它是编译期常量，正式发布也是用它编出来的 → 设置面板上那个
  「默认以管理员身份运行」**勾了也没用**，进程永远以普通权限跑；
- 而微信 4.x 是以**管理员权限**运行的。Windows 的 UIPI 规定低完整性进程的
  全局钩子收不到发往高完整性窗口的输入 —— 于是「划词不弹条」「快捷键不弹网格」
  **一起**哑掉，且一条日志都不留。

### 修法

1. **提权判定与构建开关解耦**：用户明确表达过意愿（`elevate.pref` 存在）就按
   用户的来；只有从没设置过时才回落到"构建默认 + 配置"。
2. **本机标记文件 `elevate.pref`**（数据目录）：`autoElevate` 不再只存在配置里 ——
   那份配置会被云端整份恢复、也会被前端保存的旧快照覆盖（v2.11.7 已见一次），
   而"这台机器要不要管理员"纯粹是本地决定，单独落一个文件最稳。
3. 日志更直白：`not admin, trying to relaunch as admin` / `已是管理员权限，无需提权`。

### 验证

```
not admin, trying to relaunch as admin
已是管理员权限，无需提权
bar hwnd = 0xde909e2, admin = true
```

提权后在同一台机器、同一个微信窗口里：

- 拖选文字 → `post-ocr: 本地识别补字成功（7 字）`（横条带内容）
- `Ctrl+C` → `grid: 命中网格快捷键 ctrl+c` → `grid: 唤起网格页`（网格正常弹出）

## v2.11.7 — 2026-10-31

微信里两个功能同时失效的**真根因**：不是新版本改坏了取词，而是**这个进程根本没以
管理员权限运行**（云端备份把开关翻回了关闭）。另外把微信那条"复制不动就认屏幕"
的兜底真正修通。

### 1. 根因：「以管理员身份运行」被云端备份改回关闭

日志证据（每次启动都写这一行）：

```
auto-elevate 已在设置里关闭，以普通权限运行
bar hwnd = 0x68e112e, admin = false
```

同时实测：`Weixin.exe` 是**管理员权限**（普通权限进程连 `OpenProcess` 都打不开，
`err=5`）。Windows 的 UIPI 规定低完整性进程的全局钩子**收不到发往高完整性窗口的
输入** —— 于是「划词不弹条」和「快捷键不弹网格」**同时**哑掉，一条日志都没有。
用户看到的就是"上个版本还能在微信用，这个版本就不行了"，而代码其实没动这两块。

开关为什么会变：启动同步里 `if 云端较新 { 整份恢复到本机 }`（日志
`云端「config(2026-10-31 21-01-44)」较新，已恢复到本机`）。云端那份是几十分钟前
上传的，里面 `autoElevate` 还是 false —— 整份覆盖就把用户刚勾上的选择翻回去了。

**修法**：`autoElevate` / `autoStart` 是**机器本地**属性（有没有管理员、要不要开机
自启），云端恢复之后按本机原来的选择写回去（新增 `restore_local_only_settings`，
只在真的不一致时落盘，并留一行日志）。

### 2. 微信里"复制不动"的兜底现在真的能用

上一版加了"复制失败就看屏幕"，但三个提前返回**都是裸 return**，实测结果只有一行
`改看屏幕（本地识别补字）`，后面什么都没有。查出两处：

- **横条先被收掉**：`bar-away` 判据是"指针离横条多远"，用户划完手一抬常常已经
  离了 500px（日志 `指针离横条 522px`），横条在补字后几毫秒就被收，
  `post_ocr_fill` 第一句 `is_bar_shown()==false` 直接返回。
  新增 `CAPTURE_IN_FLIGHT`（RAII 守卫）：补字期间不收条，做完照常按距离收。
- **选区太薄**：横着拖选时高度是 0，原来只补上下各 10px = 20px 高的细条，而一行
  中文在这个 DPI 下有 16~18px，贴边切字 → 本地 OCR 直接返回"没有识别到文字"。
  改成上下各 16px 并保底 40px。
- 每条提前返回都补了日志，以后不会再"静默消失"。

### 验证（本机真实微信窗口，管理员权限注入）

```
post-copy: 复制没拿到文字 —— 改看屏幕（本地识别补字）
post-ocr: 截取 (2202,1590) 268x40 → 268x40
post-ocr: 本地识别补字成功（7 字）
post-ocr: 本地识别补字成功（10 字）
```

快捷键：`grid: 命中网格快捷键 ctrl+c` → `grid: 唤起网格页（文字 0 字）`（网格正常
弹出；微信那张复制拿不到字，取字为 0 是它的既有行为）。

## v2.11.6 — 2026-10-31

附加功能页两处：图标"缩水"、以及输入框里莫名多出的字母 `c`。

### 1. 抠图 / 文字识别 / 翻译 / 包裹符号 的图标偏小

- **成因**：这四个走的是线稿 SVG 或文字徽标，图形本身只占 24 单位网格的一半
  上下（包裹 55%×48%、文本处理 54%、抠图 70%×62%），而子导航的图标框只有
  14px —— 折算下来包裹只有 **7.7px 宽**、抠图 9.8px，而旁边的 emoji 是 13px，
  所以看着"小一号、很突兀"。翻译那张 PNG 还自带 33%×42% 的透明留白，
  14px 里只画到 9px。
- **修法**：
  · 三张线稿图重绘，把图形铺满 24 网格（包裹 55%→78%、抠图 70%→77%）；
  · 子导航图标框 14 → 15px，描边统一提到 2.4（线稿在 15px 下 1.6 的描边只有 1px 出头）；
  · 翻译的 PNG 按留白比例放大 1.35 倍（识图那张是满幅，不动）；
  · 文字识别徽标 7.5 → 9.5px 并加粗。
- **验证**：子导航整条截图逐格量"墨量"（框内非背景像素占比）——
  包裹 21.2% → 34.2%，抠图 31.8% → 40.2%，翻译 42.3% → 43.7%，
  文本处理 44.0% → 52.7%，与 emoji 图标（44%~49%）拉平。

### 2. 输入框里莫名多出字母 `c`

- **成因**：取词的第三条通道 `post_ctrl_c_to_focus()` 会向**焦点窗口**直接
  `PostMessage(WM_KEYDOWN, VK_C)`。Ctrl 的按下状态只存在于**线程级**键盘状态
  （还得先 `AttachThreadInput` 才能共享）—— 一旦 attach 失败，或者焦点控件
  属于另一个线程，目标窗口收到的就是**一个光秃秃的 c 键**，编辑框照单全收，
  于是输入框里多出一个 `c`。
- **修法**：这条通道**默认关闭**（排障时用 `QS_ALLOW_KEYMSG=1` 可临时打开）。
  它实测也换不来收益：微信 4.x 收到它照样不复制，其它程序有 SendInput /
  `WM_COPY` 就够了；而"复制失败"现在有本地识别兜底，丢它不影响取词。

## v2.11.5 — 2026-10-31

微信（Qt 4.x）里"选中文字不弹条/没字"的真正根因：**微信忽略合成 Ctrl+C**，
而它又以管理员权限运行 —— 普通权限的 QuickAchieve 连钩子都收不到它的输入。

### 1. 权限不对等（根因，两个症状的共同来源）

实测证据：

- `Weixin.exe` 以**管理员权限**运行（非提升进程连 `OpenProcess` 都打不开它的 pid）；
- 用户这边 `auto-elevate 已在设置里关闭，以普通权限运行`，`admin = false`；
- 提权后同一个拖选，微信里选区正常出现（蓝色高亮 1787→2779 像素），
  但 **QuickAchieve 日志里一条鼠标事件都没有** ——
  低完整性进程的全局钩子收不到发往高完整性窗口的输入（UIPI）。

所以：**划词不弹条、快捷键不弹网格，是同一个原因**（钩子根本没收到事件）。
处理：设置里把「默认以管理员身份运行」打开（本次已帮你打开）；开启后微信里的
划词与快捷键都会正常触发。

### 2. 微信忽略合成 Ctrl+C（补字为什么总是空）

提权后横条能弹了，但内容仍是空的。实测：在微信里选区（屏幕上是蓝的）之后发一次
合成 Ctrl+C，**剪贴板一个字都没变**（还是测试前写进去的 MARK 值）——
微信 4.x（Qt）忽略带 `LLKHF_INJECTED` 的按键，三条复制通道（合成按键 / `WM_COPY` /
按键消息）全都拿不到。

修法：复制通道全废之后，**改看屏幕** —— 把刚才划过的那块矩形交给**本地 OCR**
（Windows 内置、不联网、50~150ms），认出来再用 `push_late_text` 补进已经显示的横条。
只在"复制失败"这一支触发，正常软件一次都不会走到；弹条速度不受影响。

⚠ 顺带修了一个必现的小坑：横着拖选时 `y0 == y1`，选区高度是 0，直接截屏是空条 ——
现在给选区补一圈内边距（上下 10px、左右 4px）再识别。

## v2.11.4 — 2026-10-31

微信（4.x，Qt 多进程）里两个"点了没反应"的根因修复。

### 1. 微信里选中文字不弹横条：其实是"弹了但永远没字"

- **根因**：微信 4.x 是多进程 Qt 应用，「鼠标底下那个窗口」属于渲染进程，
  「占着前台的」是主进程 —— 两个 pid 天然不同。而弹条后的补字复核
  （`capture_selection_fast`）只认 `前台 pid == 划词目标 pid`，于是**每一次**都走进
  「前台已经换人，不发 Ctrl+C」直接放弃：横条弹出来了、内容永远是空的，
  看着就像"根本没弹"。
- **修法**：判据从"pid 相同"改成"**可执行文件相同**"——同一个软件的不同进程
  就是同一个应用，把选区复制回来正是用户刚才那一下的意图；跨软件仍然拦住。
- **兜底**：快通道（SendInput）拿不到时，退到完整三级通道（合成按键 → `WM_COPY`
  → `WM_KEYDOWN`）——微信 4.x 会忽略带 `LLKHF_INJECTED` 的按键，那两条窗口消息
  不依赖按键注入。

### 2. 微信里按快捷键不弹网格页：被"复制取词"开关连坐

- **根因**：网格快捷键的判定里写着 `&& trigger_copy` —— 那个开关的本意是
  "复制时弹文字横条"，和网格页毫无关系。用户在微信里为了不被 Ctrl+C 打扰把它
  关掉之后，网格快捷键就一起哑了，而且**一行日志都没有**（条件不成立 = 静默跳过）。
- **修法**：解耦，网格只受自己的 `grid_enable` 管；命中/被拦都留日志。

### 验证

- Edge（Chromium 多进程，与微信同属"pid 跨进程"场景）里拖选文字：修复前
  `capture(exact): 前台已经换人 → 保持空条`，修复后 `post-copy: 补字成功（30 字）`。
- 关掉「复制取词」后按 Ctrl+C：修复前无任何日志、网格不弹；修复后
  `grid: 命中网格快捷键 ctrl+c` → `取字 30 个` → 网格正常弹出。

## v2.11.3 — 2026-10-31

网格页实时预览的"白框"与对齐、硅基流动识别"框完没内容"的根因，外加一趟全局巡检。

### 1. 实时预览里那个方形白框：来源是 iframe 的合成层白底

- **根因**：预览文档本身是透明的，但 `.bar` 上有 `backdrop-filter` +
  `will-change: backdrop-filter`，Chromium 会把 iframe 变成独立**合成层**并铺一层
  白色画布 —— 于是网格旁边多出一个白方块，而且磨砂采样到的也是这块白（玻璃感全错）。
- **修法**：让预览文档显示**父页面舞台背景的同一块切片**（取父页面的
  `background-image`，按 iframe 在舞台里的偏移做负定位、按舞台尺寸定背景大小），
  接缝为零。实测截图近白像素从 14.3% 降到 0.1%。
- **顺带修对齐**：舞台高度 360px 比默认内容（366px）矮 6px，每次都冒竖向滚动条；
  滚动条只占右侧，`margin:auto` 的居中就被推得左偏 7~8px。高度改 372px +
  `scrollbar-gutter: stable both-edges`。实测左/右间距 74/74、上/下 21/21，
  视口 820 / 1280 宽下同样对称。

### 2. 硅基流动「框选完内容消失」：默认模型被平台下线了

- **根因**：注册表里硅基流动的默认模型是 `Qwen/Qwen2.5-VL-32B-Instruct`，
  硅基流动已 **2026-04-29 下线**该模型（连同 Qwen2.5-VL-72B / Qwen2-VL-72B）。
  接口回 400 + 空正文 → 用户看到的就是"框完什么都没有"。
- **修法**：默认模型换成 `Qwen/Qwen3-VL-30B-A3B-Instruct`（模型广场里状态 Available）。
- **加一句人话**：OpenAI 兼容引擎返回的模型类错误（`Model does not exist` /
  404 / not support…）现在会自动附上「该模型可能已下线或名称填错，去 设置 →
  附加功能 → 文字识别 里换一个」。

### 3. 百度云 OCR 链接核查

申请页（`console.bce.baidu.com/ai-engine/ocr/overview/index`）与文档
（`cloud.baidu.com/doc/OCR/s/Ek3h7xypm`）都已写入注册表并能正常返回；
`接口地址(base)` 为空是**设计如此**——百度走固定 endpoint，`needBase=false`。
所以"报无法识别"与链接无关，是引擎被替换 / 模型下线 / 缺凭据这三类原因，前两类已修。

### 4. 全局巡检

设置页 9 个分页逐页检查：无横向溢出、无控制台报错、各分组子页与顶栏对应关系正确
（按应用 → `appbind`、数据 / 关于的分组导航正常）。

## v2.11.2 — 2026-10-31

**绑定了识别引擎却不按它跑**的根因修复（本地 / 百度云 / 其它引擎都受同一个影响），
外加一趟识别链路的隐患清理。

### 1. 根因：两层"好心兜底"把用户选的引擎换掉了

复现日志（绑定 `@ocr:baidu`，本机没配百度密钥）：

```
ocr: 本轮强制引擎 = baidu
ocr: 这一轮用「Windows 本地」识别（还没配在线引擎的凭据）
ocr: 这一轮名单里全是缺凭据的引擎，已临时补上本地识别
ocr: 并行 windows 用时 7 ms（失败）        ← 跑的是本地，不是百度
```

- **第一层**：`ocr_plan_with_local_fallback` 发现名单里没有一家凭据齐，就**悄悄
  补上 Windows 本地**（本意是"别让用户点了没反应"）。于是"点百度 → 跑本地"。
- **第二层**：结果页的"参与名单"在 `parts` 为空时退回**配置里的默认引擎**，
  而绑定那一轮可能一家都没成 —— 界面就把默认那家摆出来了。

所以换成本地也好、换成百度云也好，现象一模一样：**选的是 A，跑/显示的是 B**。

### 2. 修法

- 绑定了引擎（`@ocr:<id>`）的轮次**不再做本地兜底**：缺凭据就明确告知
  「还没配百度云的凭据，已帮你打开设置页」，不再偷偷换人；
- 绑定引擎**失败时仍然打开结果窗**（以前只弹一条转瞬即逝的提示，正文空空如也），
  窗里写明"哪一家、为什么失败"；
- 结果页的名单改由后端**本轮计划**（新命令 `ocr_plan_now` / 载荷 `plan` 字段）驱动，
  `parts` 为空时也不会退回配置默认值；
- 结果页点「重新识别」时也按本轮计划的第一家跑（以前会跳回配置默认）。

### 3. 同源隐患清理

- 本地识别失败分支的注释写着"失败也把结果窗叫起来"，代码却只发提示 —— 已按注释实现；
- 各引擎的空结果统一是"没识别到文字"，并且在提示里带上引擎名；
- 重试口径核对：OCR.space / 有道 / 腾讯 / Mistral / OpenAI 兼容都走
  `post_form`/`post_json` 的瞬态重试（连接层 / 429 / 5xx），鉴权与参数错不重试；
- 单引擎超时 25s、整轮总闸 90s，超时会落一条"识别超时"说明，不会静默。

## v2.11.1 — 2026-10-31

六处修正：设置页文案、附加功能图标配色、**Ctrl+C 导致剪贴板回退失效**、
网格页二级菜单记忆、绑定引擎后的识别界面与命名。

### 1. 设置顶栏：「网格页设置」→「网格页」

### 2. 附加功能那排图标改成彩色

抠图、包裹符号、文本处理的图标原来走 `currentColor`（单色），和翻译 / 识图
那两张真彩色位图摆在一起明显缺一档。现在：

- 抠图 = 紫色虚线选区 + 琥珀主体剪影；
- 包裹符号 = 青色包角 + 琥珀文字线；
- 文本处理 = 蓝色纸 + 浅蓝文字线 + 琥珀记号。

### 3. 剪贴板回退失效（根因是 Ctrl+C 本身）

网格页 / 横条是用 Ctrl+C 唤出的，**这一下已经把剪贴板改成了选区内容**。
包裹符号、文本处理里那句 `snapshot()` 抓到的是"复制之后"的值，回写成功再
"还原"等于把选区又放回去 —— 所以用户看到的是"根本没回退"。

- 钩子在 Ctrl+C **进入目标程序之前**抢一份原剪贴板（只读文本、单次开剪贴板、
  失败就放弃，绝不拖慢钩子）；
- 回写时优先还原这一份（60 秒内有效、一次性），没有才退回原来的 `snapshot()`；
- 读取失败（剪贴板被别的程序占着）时行为与之前一致，不会更糟。

### 4. 网格页不再保留上次展开的二级菜单

每次唤起网格页都会收起包裹符号菜单、右键菜单、引擎 / 收藏面板 ——
以前它们会原样留在屏幕上、还叠在网格上面。

### 5. 绑定具体引擎后，识别界面跟着变

网格里点「本地识别」这类绑定了模型的格子时，后端确实只跑了那一家，但结果页
仍按设置里的默认引擎画（标题、文本区、底部段控全是默认那家），看起来就是
"弹出来的还是默认的文本识别界面"。

- 结果页改为**以这一轮真实返回的 parts 为准**生成参与名单；
- 换新图时清掉上一轮的名单，不会串到下一张图。

### 6. 二级项只显示自己的名字

`@ocr:windows` 这类绑定格子原来显示成「文字识别 · 本地识别」，现在只显示
「本地识别」（翻译、识图同理）。模型名还没登记回来时退回主功能名。

## v2.11.0 — 2026-10-31

五件事：网格页"内容就绪才关"真正覆盖全部格子（并修掉它自己堵死目标的根因）、
附加功能页状态与滚动同步 + 图标归位、通知只在实际用功能时出现、包裹符号与文本处理
不再霸占剪贴板、包裹符号可以逐项摆到横条/网格。

### 1. 网格页：点完任意一项，内容就绪才关

- **根因一（主因）**：`wait_raised` 在命令线程里 `while` 轮询，把**它正在等的那个
  窗口**堵住了 —— OCR 区域窗要在主线程闭包里 build，实测"等满 2.6 秒超时 → 窗口这才
  出现"，正好是最坏结果（网格先收、内容后到）。
- **根因二**：判据只看"前台不是横条"，输入法候选窗 / UAC 提示闪一下都算命中，也分不清
  "我们自己的窗口"和"别的软件"。
- **根因三**：`@txt:<op>` 与 `@wrap:<key>` 是"命令返回就 `hide_bar`"，粘贴还没落地。
- 改法：新增 `probe_ready(kind)` 单次探测（`self` = 我们自己的窗口，`foreign` = 别的
  进程），前端每 70ms 问一次、**连续两次同一个句柄**才算就绪；超时兜底收起，失败保留网格
  并提示。`dismiss_bar` 收条时不再抢回前台（目标窗口已经起来就撒手）。
- 覆盖：引擎 / 智能直达 / 外部软件 / 文字识别 / 翻译 / 识图 / 文本处理 / 单项包裹。
  收藏夹面板与包裹菜单属于"内容就在横条里"，不关闭。

### 2. 附加功能：分类与滚动同步，图标归位

- 切回「附加功能」时子页回到「AI 工具」，但滚动位置原样留着 —— 现在**一起归零**
  （要么都保留、要么都重置）。
- 子导航那排不再写死 emoji：文字识别 / 翻译 / 识图 / 包裹 / 文本处理都走各自真正的图标
  （翻译、识图会跟着用户换过的图走）；抠图有了自己的「虚线选区 + 主体剪影」，
  不再和文本处理共用 ✂️；包裹符号换成"包角 + 文字线"，不再被认成链接/附件。
- `qsFuncIcon('@img')` 不再 clone 横条那颗旧内联 SVG（设置页拿不到会掉成一个点），
  `@ocr` 统一成横条那枚 accent 色 OCR 徽标。

### 3. 通知：只在实际用功能时说一句

- 横条 / 网格页"弹出"不再播报（只在实际执行功能时提示）；
- 内容 `已使用：<功能>[ · <软件>]`，包裹符号带具体符号名（`包裹符号 · 书名号`）；
- 同一功能 **60 秒一次**，跨软件不重新计时；总开关关掉即完全不弹；
- 清掉了 v2.10.0 留下的空 `if` 与失效注释。

### 4. 包裹符号 / 文本处理不再霸占剪贴板

- 以前回写成功后结果一直留在剪贴板，用户原来复制的东西被顶掉；
- 现在 `snapshot → 写入 → 回写成功 → restore_if_unchanged`（150ms 后再还，
  等目标程序真正读到剪贴板）；**没写回时保留结果**，供手动 Ctrl+V。

### 5. 包裹符号可以逐项配置

- 新增 `@wrap:<key>`（12 组符号各一个哨兵），设置页那 12 行各有「加到横条 / 加到网格页」；
- 单项格子点一下**直接套用/拆掉**这一组并回写，不再先点开菜单；整颗 `@wrap` 仍弹 12 组菜单。

## v2.10.0 — 2026-10-31

五件事：网格列表补图标、附加功能不再记忆、**新增文本处理**、网格页"内容就绪才关"、
通知频率收紧。

### 1. 网格设置的格子内容：每项都有图标

「格子内容」那张列表里，原来 24px 的图标位只放着一把 `⋮⋮` 把手，整列看着是空的。

- 把手单独拆成 `.grip`，图标另占 `.ic`，和「横条上的引擎」那页版式一致；
- 取图顺序：内置功能（OCR / 翻译 / 识图 / 包裹 / 文本处理）→ 智能直达 → 外部软件
  → 收藏夹目录 → 普通引擎（自定义图 → icons 目录默认图 → 引擎内置图 → 字母徽标）；
- 最后一定落到 `iconNode()` 的字母徽标兜底，**不会出现空白格**；
- 网格页上也加了同样的兜底（`ensureGridIcon`），哨兵定义被删时不会留空格。

### 2. 附加功能不再记忆上次的子页

- 每次进「附加功能」都回到第一项「AI 工具」（`NO_SUB_MEMORY`）；
- 「数据」「关于」两栏仍是老行为（页数少、常是回来看一眼），不受影响。

### 3. 新增「文本处理」（附加功能 → ✂️ 文本处理）

八件，**每一件都能单独加到横条或网格页**（哨兵 `@txt:<op>`）：

| 功能 | 说明 |
|---|---|
| 智能去空格 | 折叠多余空格，去掉中文之间、行首行尾的空白（保留英文词间空格） |
| 智能换行 | 把排版断开的行接回一段；句末标点、列表、编号、表格的换行不动 |
| 标点转全角 `,;:!?()` → 中文标点 | 不动小数点与网址 |
| 标点转半角 | 全角标点 → 英文标点，`。` 后面跟数字时保持原样 |
| 英文转小写 / 转大写 | 中文与符号不动 |
| 首字母大写（每词） / 句首字母大写 | 后者按 `. ! ?` 和换行断句 |

- 后端新命令 `text_op`：接文字 → 变换 → 复制结果 → **可选写回原软件**
  （复用包裹符号那套"退格 + 粘贴"，带串行锁）；
- 横条 / 网格里点一下就把**选中的那段文字就地改写**，写完收起；
- OCR 结果框下方也有同一个菜单：划一段就只处理那一段，没划就整段，直接替换文本框；
- 格子名称只显示那一件的名字（「智能去空格」），不再带「文本处理 ·」前缀。

### 4. 网格页：内容真正显示出来才关闭

以前点完一项，后端会**先收横条再拉起浏览器** —— 内容还没出现，网格就没了，
中间空一屏桌面，看着像闪了一下。

- 新增 `bar_hold`（挂起/解除收起）与 `wait_raised`（等目标窗口到前台）；
- 前端所有"打开外部内容"的格子（引擎 / 智能直达 / 外部软件 / 文字识别 / 翻译 / 识图）
  统一走 `gridOpenThenClose`：先挂起 → 执行 → 等目标窗口真到前台（最多 2s）→ 再收；
- 命令报错（没打开成功）→ **不收条**，弹一句提示，网格留在原处让用户重试；
- 包裹符号 / 收藏夹的产物本来就在横条里，不走这套（走了会被当成"目标没出现"）；
- 挂起有 20 秒自解锁，前端异常也不会把横条钉死。

### 5. 通知频率收紧

- **弹划词横条、开网格页不再提示**（换一个应用就弹一次，等于播报"我在哪儿打字"）；
- 只在真正用了功能时提示一次：文字识别 / 翻译 / 识图 / 文本处理；
- 内容改为「已使用：<功能> · <软件>」；
- 同一功能 **60 秒**内只提示一次，且**不再按软件分桶**（以前是"同一软件 10 秒一次"，
  在两个编辑器之间来回切着用 OCR 会每切一次弹一次）。

---

## v2.9.2 — 2026-10-31

三处布局/归属的收尾。

### 1. 网格页实时预览：水平方向也真正居中

以前只有"看着像垂直居中"：iframe 被撑成舞台的 100% 宽，横向根本没有余量，
里面再写 `justify-content:center` 也没得可分配；同时舞台内边距是
`0 8px 8px 0`（只有右、下），面板本身还整体偏左、偏上 4px。

- `gridpreview.html`：舞台内边距改成**四边等值 8px**；尺寸上报改成按 stage
  外框算（以前报 `body.scrollWidth`，而 body 是 `width:100%`，报上去永远等于
  iframe 宽度，父页面没法把 iframe 缩到内容大小）；
- `settings.css`：`.gprev-wrap` 改 flex，iframe 用 `margin:auto` 居中 ——
  小则左右上下同时居中，大则 auto 外边距退化为 0、从左上开始可滚动，
  不会像 `justify-content:center` 那样把左边裁掉；
  顺手删掉一条重复的 `.gprev-wrap iframe` 规则（后写的那条会把宽度打回 100%）；
- `settings.js`：iframe 宽高都按内容尺寸回填。

实测 3×3（160×222 的 iframe）：舞台内左右各 186px、上下各 69px，中心偏差 0；
4 列、2 列、窗口 380/560/900px 下同样是 0 偏差，内容超出时才出现滚动。

### 2. 格子内容行的「显示模式」下拉

根因有两条：`.mini-sel` 写在 `.txt` **前面**，被 `.txt` 的
`width:100% / padding:8px 11px / font-size:12.5px` 整条覆盖 —— 26px 高的框里
塞了上下各 8px 内边距，文字被削掉大半；宽度又是"跟着内容走"的，
换个选项就把旁边的「移除」挤到第二行，整行高度和整列宽度都跟着抖。

- 样式挪到 `.txt` 之后，宽度写死 96px、`flex:0 0 auto`、上下不留内边距、
  自绘下拉箭头（原生箭头在窄框里会被裁）；
- 实测四个选项来回切：下拉恒为 96×26、位置不变、行高恒为 42（原先 56，两行）、
  文字不再裁切、与「移除」间距恒为 4px 且垂直居中。

### 3. 「默认图标」按钮归属统一

- 统一叫「默认图标」（原先横条引擎行叫「默认」，自定义引擎 / 外部软件那页
  叫「默认图标」，同一个动作两种叫法）；
- 明确它是**同级独立按钮**，固定在「编辑图标」右边，点完图标回内置图、
  这颗按钮随之消失（没有自定义图标可恢复了）；
- 图标编辑窗口里**没有**「默认图标」这个控件（它的按钮只有自动抠图 / 参数 /
  涂抹 / 跳过编辑 / 导出 / 取消 / 保存），恢复默认图标只在这一排按钮里做。

---

## v2.9.1 — 2026-10-31

内部清理，界面与行为同 v2.9.0。

- 横条引擎行的 `mk()` 去掉已经没人用的第三个参数（class）：它当初只为被删掉的
  ↑↓ 按钮定宽，现在所有操作按钮都是同一个 `.mini`，留着只会让后来的人以为还有别的样式；
- 8 处调用一并收掉多余的 `''` 实参。

---

## v2.9.0 — 2026-10-31

两处界面收拾，都是"把重复的东西删掉、把该说的状态说清楚"。

### 1. 横条引擎列表不再有 ↑ / ↓

顺序本来就能按住拖动，箭头是同一件事的第二套入口，还占掉两个按钮的位置。

- 每行只留「换图标 / 移出」（分隔线是「删除」），位置调整统一走拖拽；
- 一并删干净：两个按钮的点击处理、`move_bar_item` 的按钮绑定、边界禁用逻辑
  （`up.disabled` / `dn.disabled`）、只为它们存在的 `.mini.icon-only` 样式，
  以及字典里「上移 / 下移 / 已经在最前面了 / 已经在最后面了」四条译文；
- `move_bar_item` 命令本身保留 —— 拖拽排序（`endDrag`）还在用，
  智能直达列表的「上移一位 / 下移一位」也走它。

### 2. 「添加引擎」列表直接标出"是否已在横条"

自定义引擎（微信截图、章鱼速贴快捷输入这类）以前只能从右侧按钮有没有变蓝来猜
在不在横条上，还得看「编辑图标 / 默认图标」那两行。

- 现在**紧挨着类型气泡（搜 / 开 / 快捷键）**显示状态：
  - 没加 → 一颗「添加到横条」小按钮，点一下直接加到横条末尾；
  - 已加 → 只留一个静态「已在横条」标识，不再放可点的按钮
    （移出仍在「横条上的引擎」那页，那里还有拖拽排序）；
- 右侧原来那颗「加到横条 / 已在横条」切换按钮删掉了，同一件事不再有两个入口；
- 空壳定义（没填地址 / 没填按键，横条上根本画不出来）两颗都不给，
  红字说明原因；历史配置里已经挂着引用的，仍保留「从横条移除」清理入口。

---

## v2.8.1 — 2026-10-31

两个问题，都是"做了一半、差最后一公里"。

### 选板里的引擎分类改成真正复用「更多引擎」

- **原因**：v2.8.0 我只是"照着「更多引擎」做了个像的手风琴"——大类折叠、主题组、分类标题
  都是另写的一套，条目标签也是自己排的。虽然层级看起来接近，但它和面板**不是同一套代码**，
  所以两处的胶囊样式、下钻节奏、每级显示什么都会慢慢跑偏（用户一眼就看出来"不一致"）。
- **改法**：**删掉那套自研分类**，选板里的引擎区直接调面板自己的函数：
  - `panelTree()` —— 同一份目录数据（`qsCatalogGroups`）
  - `appendGroupNav()` —— 一级：全部引擎 / 网页引擎 / 软件引擎 / 快捷键引擎
  - `appendPickNav()` —— 二级中类（搜索引擎 / 直达网页 / 软件搜索 …）+ 三级小类（网页 / AI 工具 / 知识 …）
  - `panelRowCell()` —— 同一颗引擎格子（图标、名称、搜/开/键 角标完全一致）
  两个导航函数加了可选的 `ctx`（状态 + 重画回调），面板不传就是原来那套全局状态，
  选板传自己的一份 —— **同一套代码，两个入口，互不干扰**。
- 选板顶部只留一颗「引擎」胶囊（原来拆成网页/软件/快捷键三颗，正是"另做一套"的痕迹），
  进去以后用面板那三行胶囊筛。
- 顺带：已经在网格里的引擎格子压暗，点了会提示"已经在网格里"。

### 网格页编辑态无法调整长宽

- **原因**：抓手（`.qs-grz-*`）确实建出来了，但 v2.6.x 有一条
  `.bar.qs-grid > *:not(.engines):not(.qs-ghead):not(.qs-gpick) { display: none !important }`
  —— 用来隐藏横条专属元素的。`.qs-grz-wrap` 没在例外名单里，于是被整块 `display:none`：
   DOM 里查得到、`querySelectorAll` 数得到，**但看不见也点不到**
  （所以自测时用合成事件"拖"出来的尺寸变化是假象，真实鼠标根本没有落点）。
- **改法**：把 `.qs-grz-wrap` 加进例外；三条拖动带（右边缘改宽 / 下边缘改高 /
  右下角同时改）现在真的可见可拖，松手 `set_grid_size` 落库。
- 自测改用 CDP `Input.dispatchMouseEvent`（真实鼠标事件）验证：104×76 → 124×96，配置同步保存。

---

## v2.8.0 — 2026-10-31

三处修复 + 一条「选定就用选定的」的口径落实。

### 「文字识别模型 / 翻译模型」选不中

- **原因**：选板里每条模型的名字都是同一个哨兵（`@ocr` / `@trans`）。点「百度 OCR」
  和点「本地识别」加进网格的是**同一颗格子**，具体用哪家还看设置里的全局默认 ——
  所以看起来"选了没反应"，而且第一次加完之后其它条目还会全变成"已在网格里"。
- **改法**：模型条目改成**绑定具体模型**的格子名 `@ocr:<id>` / `@trans:<id>`
  （设置页那个「＋ 添加内容」弹窗同样改了），`added` 也按具体 id 判断 ——
  现在两条不同的 OCR 模型可以同时存在，各点各的。

### 「网页引擎」改成和横条「更多引擎」一样的点开式

- **原因**：选板里三个引擎大类原来是**一次性全铺开**的（813 项全在列表里），
  和横条「更多引擎」的"先选大类、再看子类"不是一个节奏，两个界面看着像两个软件。
- **改法**：大类变成可点开的折叠条（默认只显示「网页引擎 700 / 软件引擎 60 /
  快捷键引擎 20」三行），点一行才展开下面的**主题组 → 分类 → 条目**；
  搜索时自动展开命中部分（不然搜完还是空列表）。折叠状态每次打开选板重置。

### 网格页编辑态可直接拖长宽

- **原因**：以前要改格子大小只能去设置页改数字；网格页本身（尤其编辑态）
  没有任何"就地调整"的入口。
- **改法**：进入编辑态后，面板**右边缘 / 下边缘 / 右下角**各有一条拖动带
  （和设置页预览里那三个同一套手感），拖动即时改 `--gcw/--gch`，松手写回
  `set_grid_size`；只有编辑态才出现，只读时不该有能拖的东西。

### 选定即生效：绑定的模型就是执行时用的那一家

- `ocr_start(engine)` / `trans_start(text, engine)` 新增可选参数；绑定格子把它
  传下去，后端用 `OCR_FORCE_ENGINE` / `TRANS_FORCE_ENGINE` 记住**这一轮**用它：
  - OCR 计划直接变成 `[该引擎]`（不掺全局默认，也不掺「同时识别」名单）；
  - 翻译窗的名单同样只剩它一家；
  - 普通入口（横条按钮 / 快捷键）传空 → 立刻清掉上一次的绑定，回到全局口径。
- 单测 `强制引擎时只跑那一家` 把这条口径钉住（含"未知 id 不能把计划弄空"）。

### 工程

- 新配置项没有增加：绑定关系直接写在格子名里（`@ocr:windows`），
  所以旧配置、旧备份都能读，不需要迁移。
- `shared.js` 新增 `qsFuncBound / qsFuncBase / qsRegModelName / qsModelName`：
  横条、网格预览、设置列表三处共用同一套解析，
  `qsDisplayName('@ocr:baidu')` → 「文字识别 · 百度 OCR」，`qsFuncIcon` 用基础哨兵那张图。

---

## v2.7.0 — 2026-10-31

网格页从"能看能加"变成"能自己调"，同时把预览和实际的几处不一致修掉。

### 实时预览：能拖了

- **拖右边缘 / 下边缘 / 右下角**直接改格子宽高：预览实时变，松手前设置页的数字框
  已经跟着动，停手 350ms 自动保存 —— 不用再"改数字 → 点保存外观 → 回头看"。
- **直接拖动预览里的格子**调整顺序，松手即保存，和「格子内容」列表的拖动排序是
  同一条落库路径（两边永远一致）。
- 预览上悬停会出现两条淡蓝色调节条 + 右下角抓手，底部还有一句提示。

### 容量与溢出：行数会自己长

- 设置里的「行」现在是**最少几行**。3 行 3 列最多 9 项，加到第 10 项时网格页
  **自动多出一行**（4 行 12 格），删回 9 项又自动收回到 3 行。
- 规则统一成 `行 = max(配置行数, ⌈项数 ÷ 列数⌉)`，上限 10 行（100 格）。
  真网格和设置页预览用的是同一个算法，不会再出现"预览 3 行、弹出来 4 行"。
- 「外观」下面会直接写出「当前内容 10 项、3 列 → 实际显示 4 行」，改内容时不用猜。

### 预览图标和实际不一致（包裹符号）

- 根因：预览页对 `@ocr`/`@trans`/`@img` 用的是 emoji（🔤🌐🖼），而真网格用的是
  `qsFuncIcon()` 画的 SVG；`@wrap` 连 emoji 都没有，落到设置页的字母徽标分支 ——
  预览里是个"W"，真网格里是那颗 `[ ]` 线框图标。
- 现在四个内置功能在预览里一律走 `qsFuncIcon()`（和横条、网格同一份实现），
  图标逐字节一致（实测包裹符号两边输出都是 292 字节的同一段 SVG）。

### 小尺寸格子不再"只剩图标"

- 以前格子高 < 66px 会**直接把名称藏掉**，用户明明设的是「图标 + 名称」。
- 现在改成**紧凑横排**：图标在左、名称在右，40px 高的格子里名称照样看得见
  （实测 104×48 的格子里名称 67×14、完整落在格子内）。

### 单项显示样式覆盖

- 网格级「外观 → 格子文字」是**默认样式**；「格子内容」列表每一行右侧新增一个下拉框：
  **跟随默认 / 图标+名称 / 只图标 / 只名称**，只覆盖这一项。
- 典型用法：智能直达那一格只显示备注文字（网页标题太长、图标反而占地方）。
- 三种模式在**预览、真网格、设置列表**三处口径一致（真网格 `gridCellMode()` 与
  设置页 `gridItemMode()` 是同一套判断：单项优先，否则跟网格级）。
- 顺带：格子里的智能直达名称改用 `qsGoLabel()`（备注 > 名称 > 目标），
  和横条、选板、设置列表统一 —— "只名称"模式下看到的就是网页标题。

### 工程

- 新配置 `grid_item_style`（`{ "<格子名>": "icon"|"text"|"both" }`），
  `normalize_grid_pages` 第 ⑥ 步清掉非法值；删除条目后**保留**它的样式
  （加回来还在，不用重设）。
- `set_grid_items` 现在会同步刷新预览；`gridSaveItems` 末尾补了 `pushGridPreview()`。
- 预览 iframe 的排序消息曾把 `from` 发成 -1（`onDragEnd()` 先清索引再读），已修。

---

## v2.6.9 — 2026-10-31

一句话：**选板拖出来的长宽会记住了。**

- 网格页「添加到这一格」的窗口，拖右下角改完大小就落库（配置项 `pickSize: [宽, 高]`），
  下次打开、甚至重启软件之后还是这个尺寸 —— 用户原话「调整之后以后都这样」。
- 落库的是**夹紧之后**的真实尺寸：拖到超出屏幕（被上下限截住）也不会存下一个用不了的大数字；
  配置里给出离谱值时（手改 / 旧备份）后端还会再夹一次区间。
- 没拖过的机器仍然用默认 560×470。

---

## v2.6.8 — 2026-10-31

网格页的三处"看着别扭"修掉了，右下角提示也从系统通知换成应用自己画的。

### 网格页：左右边距 = 下边距，整体更紧凑

- **根因不是 padding**：内边距一直是四边相同的，问题在**面板宽度被头部撑开了**。
  头部（标题 + 翻页器 + ✏️ + ⚙）有 170 多 px，网格只有 88px 宽（2 列 40px）时，
  面板跟着长到 190px，网格一居中，左右各空 50px —— 而下边距只有 10px。
- **修法**：头部改成 `width:0; min-width:100%`（不参与面板的固有宽度计算），
  网格容器改 `width:max-content`（不再被拉伸成整行宽）。现在面板宽度 = 网格宽度 + 16，
  内外边距都是 **8px**：实测 3 列 40px → 左/右/下 = 8/8/8，5 列 72px 同样是 8/8/8。
- 顺带：翻页器允许收缩（页名带省略号），窄面板下头部不再溢出；面板保底 120px 宽。

### 编辑模式：叉号不再被裁掉

- 每格右上角的 **×** 是 `top:-6px; right:-6px` 探出格子边框的，而格子为了裁掉过大的
  图标/文字挂着 `overflow:hidden` —— 于是 × 只画出一半。
- 编辑态改成 `overflow:visible` + 逐格 `z-index` 抬层，× 完整可见、也不会被相邻格子压住；
  另外给 × 加了一圈面板底色描边，压在格子边框上时也分得清。

### 添加内容弹窗：放大 + 三级分类 + 可拖动长宽

- **尺寸**：从"挤在一个格子里的小浮层"改成整个面板大小的窗口（默认 560×470），
  **拖右下角可以改宽高**（下限 400×300，上限按屏幕算），松手即生效并记住。
- **分类**：和「更多引擎」面板**同一套** `qsCatalogGroups` 分类，三层往下钻：
  大类胶囊（全部 / 内置功能 / 智能直达 / 收藏夹 / 模型 / 网页引擎 / 软件引擎 / 快捷键）
  → 主题组（搜索与 AI / 知识教育 / 开发工具 / 影音娱乐 …）→ 分类（搜索 / 视频 / 购物 …）。
  实测这一版共 **813 项**：8 个主题组、27 个分类，一个不漏。
- **更好找**：条目改成"一格一胶囊"平铺（560 宽一行 3 个），标题带条数、分类带条数；
  搜索跨全部内容；已经在网格里的条目照样列出来，但会**打勾变灰**、点不动（不会再"搜不到以为丢了"）。

### 右下角提示：换成应用内置提示，时长可配

- 不再是 Windows 系统通知（托盘气泡）—— 那是系统说多久就多久。现在是一个**应用自己的
  小窗**（336×88，圆角、跟随深色/浅色、不抢焦点、不进任务栏、鼠标穿透）。
- **设置 → 通用 → 「提示显示时长」**：1~15 秒（默认 3 秒），后端还会再夹一次区间。
- **频率**：从"同一功能 4 秒一次"改成"**同一软件里的同一功能 10 秒一次**"——
  换个软件再用同一个功能，照常提示。
- 兜底：页面那边计时之外，Rust 侧还有一道 `ms + 1.5s` 的定时隐藏，提示不会赖在屏幕上。

### 工程

- 新模块 `src/toast.rs` + `ui/toast.html`，新配置 `notify_seconds`，新命令 `toast_pull` / `toast_hide`。
- 窗口样式必须在 `show()` **之后**再设一次：tao 的 `set_visible(true)` 会重写 ex-style，
  之前设的 `WS_EX_NOACTIVATE / WS_EX_TRANSPARENT` 会被冲掉（实测读回 `0x40118`，三个标志一个不剩）。
- 仓库里 Tauri 时代的 `tauri.conf.json` / `package.json` / `package-lock.json` /
  `capabilities/` / `gen/` 全部删除，版本号只剩 `Cargo.toml` 一处。

---

## v2.6.7 — 2026-10-31

这一版修 5 个问题 + 加一个「右下角提示当前功能」的通知。

### 网格页布局

- **左右/上下留白严格对称**：`.bar.qs-grid` 的内边距原来是 `7px 10px 10px`（上 7 下 10），
  网格列又总是靠左排 —— 把格子宽高都调到最小时，左边贴着、右边空一大块。
  现在内边距四边统一 10px；网格列 `justify-content: center`，剩下多少宽度**均分到两侧**
  （实测 3×3 / 40×40：左右留白都是 99.1px，预览里都是 23.1px）。
- 顺带：格子在 66px 以下**自动只显示图标**（名称本来就放不下），图标也会跟着格子收小。

### 设置页排版

- **列表不再"压缩内容"**：`.item .nm` 原来是 `flex:1 + min-width:0 + nowrap + 省略号`，
  操作按钮一多（智能直达一行 9 颗）名字列被挤成几个像素。现在名字给 150px 起的最小宽度、
  允许折行（长网址 `overflow-wrap:anywhere`），放不下就把按钮整行换到下面并靠右 ——
  只换行、不缩字号、不加整体缩放。

### 智能直达

- **添加网址自动填备注（真的修好了）**：根因是请求头 `User-Agent` 里带了中文
  （`QuickAchieve/直达`）—— HTTP 头只允许 ASCII，ureq 在**发请求前**就报错、又被 `.ok()?` 吞掉，
  于是每次都"抓不到标题"，只剩域名。现在 UA 纯 ASCII、错误写日志；
  另外补了**页面内跳转跟随**（百度 https 首页是个 227 字节的 `location.replace` 桩，本身没有标题）
  → 会跟到 http 版本再取 `<title>`，以及协议互换兜底。
  实测：`https://www.baidu.com` → 「百度一下，你就知道」，`https://www.qq.com` → 「腾讯网」。
  抓不到时会在提示里直说，并给一颗「重新抓标题」按钮。
- **备注优先当名字**：新增 `qsGoLabel()`（备注 > 名称 > 目标），设置列表、添加内容选板、
  横条/网格里的直达格子全部改用它；备注与名称不同时，名称以小字附在后面。

### 快捷键

- **在设置页按 Ctrl+C（或自定义快捷键）现在能唤出网格页**。根因不是黑白名单，
  而是**低级键盘钩子收不到"发往本进程窗口"的按键**（实测设置页里按 Ctrl+C，钩子零事件；
  在记事本里按立刻命中）。所以设置页自己用 `keydown` 接住快捷键，再调新命令
  `grid_trigger_from_ui` 转发；输入框里不拦（那里 Ctrl+C 该是复制）。
  另外顺手修了「自己家的窗口不该参与黑白名单」——前台是本程序时不再按当前程序去过滤。

### 新功能：右下角提示当前功能

- 用**划词横条 / 网格页 / 文字识别 / 翻译 / 识图**时，屏幕右下角弹一条系统通知：
  标题 `Quick Achieve`，正文「正在使用：<功能> · <软件>」，约 5 秒自动消失（可点 ✕ 立刻关）。
- 只在功能**真的启动**时弹（被暂停/黑名单/功能关闭拦掉的不弹）；同一功能 **4 秒内只弹一次**
  （横条会因鼠标移动被反复唤起，不节流会连弹好几条）。
- 走的是托盘气泡（`Shell_NotifyIconW` + `NIF_INFO`），不额外开窗口、不抢焦点。
- 设置 → 通用 → 「右下角提示当前功能」可整体关闭（默认开）。

### 工程

- 新配置 `notify_feature`（默认 true）；新命令 `url_title` / `grid_trigger_from_ui`。
- `cargo test --release`：404 通过 / 0 失败 / 2 忽略。

---

## v2.6.6 — 2026-10-31

这一版集中修「网格页设置」里的六个问题，外加一个新增选项。

### 网格页设置

- **实时预览终于居中了**：`bar.css` 里有 `body { width: max-content }`（真横条窗口靠它自适应），
  预览页沿用了它，于是 body 只有内容那么宽、`justify-content: center` 无处可用 —— 网格永远贴左。
  预览页改成 `body { width: 100% }` + `#stage { width: max-content }`，左右留白现在完全相等。
- **新增「格子文字」**（外观）：可选「图标 + 名称」或「只显示图标」，即时生效，横条与预览同步。
  新增配置 `grid_show_label`（默认 `true`，老配置读进来不会把名称藏掉）。
- **改高度不再把整页顶长**：预览舞台从"由内容撑开（min/max-height）"改成**固定高度 + 框内滚动**，
  设置页长度不再随「格子高」跳变（实测 2354 px 前后一致）。
- **间距/高度真的生效，上下格子不再重叠**：`.engines` 的基础样式带着 `align-items: center`
  （文字横条那边要图标垂直居中），网格项继承后只按内容高度（约 62px）居中摆放 ——
  高度调多大格子都不变、调小则内容溢出到下一行。网格里改为 `align-items: stretch`，
  格子按 `--gch` 撑满整行、间距就是 `--ggap`；格子再加 `overflow: hidden`，内容再挤也不越界。

### 添加内容（选板）

- **OCR / 识图 / 翻译的模型各自成组、可被搜索**：选板新增「文字识别模型」「识图模型」
  「翻译模型」三组（模型清单取自后端注册表），当前在用的那条带「（当前使用）」。
  搜「百度」能同时看到 百度搜索、百度 OCR、百度识图、百度翻译；搜「翻译」能看到各家翻译模型。
- **`@wrap` 有了正式名字**：以前 `qsDisplayName` 的固定哨兵表里**漏了 `wrap`**，
  `@wrap` 落到兜底分支被剥成英文单词「wrap」。现在显示为 **包裹符号**，并在列表里附一句说明
  （「点开一组符号（“” 《》 【】 等），把选中的文字套上 / 拆掉 / 换一对」）；
  功能格子（文字识别 / 识图 / 翻译 / 包裹符号）也都会显示"点了会发生什么"和当前模型名。

### 工程

- `Config.grid_show_label` + `apply_one_setting("gridShowLabel")` + 网格载荷 `showLabel`；
  `bar.js` 用 `qs-gnolabel` 类名统一横条与预览。
- 新增 1 条单测（老配置缺字段必须读成 `true`）。`cargo test --release`：404 通过 / 0 失败 / 2 忽略。

---

## v2.6.5 — 2026-10-31

这一版给**横条**和**网格页**都加上「按应用绑定」：可以让某个软件用一套完全不同的横条内容、
或者固定打开某一页网格页，两类组件各配各的、互不影响。

### 按应用绑定（新）

- **设置 → 按应用**：填进程名（或点「取当前应用」抓你刚才在用的那个软件）即可查看 / 修改
  它的两类配置。改完立刻生效，下次在那个软件里唤起就是这套。
- **两条独立通道**：
  - 横条 —— 存一份**完整内容**（`bar_app_items: [{app, items[]}]`），命中时整份取代 `bar_list`；
  - 网格页 —— 存**指向某一页**（`grid_app_pages: [{app, page}]`，原有能力），
    改一边不会影响另一边。
- **优先级与回退**（两类组件同一套实现）：
  `该应用专项 > 默认`；以下情况**一律回退默认**并在面板上用红字说明原因 —— 没配过、
  专项被清空、专项里的东西全不可用（引擎被删等）、绑的那页被删 / 那页是空的。
  网格页回退时返回的是**默认页的下标**，所以页名、页码、编辑目标始终一致。
- **冲突规则**：精确 > 通配；同为通配则模式更长（更具体）的优先；仍并列先配的优先；
  进程名大小写不敏感。
- **校验**：保存时遇到认不出的项**整条拒绝**并列出名字；读配置时也会把专项里失效的条目剪掉，
  剪空的整条绑定直接丢弃（展示上等于回退默认）。
- 「已配置的应用」总表把两类绑定并在一起，一条应用一行，可一键「配置」/「清除」。

### 一并包含 2.6.1 – 2.6.4 的修复

- 包裹符号真正生效：菜单纳入窗口命中矩形、`@wrap` 进哨兵白名单；点符号直接回写原窗口
  （Ctrl+V 覆盖选区，可用 Ctrl+Z 撤销），连续换符号走队列 + 逐键退格，撤销后只复制不写入。
- 网格页默认**只读**，点 ✏️ 才能加内容；重新唤起不保留上次的编辑态 / 选板。
- 添加内容弹窗：`.pickmodal[hidden]` 失效导致一进设置就挂着关不掉（已修），搜索框可正常输入、
  回车取第一条、Esc 关闭；弹层内可用滚轮滚动。
- 网格页的「添加内容」选板借前台焦点才能打字，关闭时归还；网格页支持多页 + 滚轮切换 + 按应用记住。
- 包裹按钮不再常驻（统一为 `bar_list` 里的 `@wrap`），移出横条后立即消失；删掉多余的
  「已从横条移除」文字提示；修掉包裹图标 0×0 不显示。

### 工程

- `config::resolve_bar` / `config::resolve_grid_page` 是唯一的判定入口，显示（`qs://show`）
  与设置页预览（`app_content_resolve`）共用，避免"设置页说用专项、弹出来却是默认"。
- 新增 4 条单测：横条四类回退、网格页三类回退、专项归一（空名/重复/孤儿/剪空）、两类互不影响。
- `cargo test --release`：403 通过 / 0 失败 / 2 忽略。

---

## v2.6.0 — 2026-10-31

这一版把**网格页**和**设置结构**一起理顺：网格页能直接编辑、翻译真的能用、预览与横条一致；
设置页从 16 个平铺分页收成 8 个（其中 3 个带组内导航）。

### 网格页

- **实时预览与横条预览同一套舞台**：复用 `.preview-stage`（同样的纹理底、圆角、内边距），
  内容居中；主题为深色时舞台也跟着变深 —— 不再是"深色网格贴在一块纯白底上"。
- **新增 ✏️ 编辑按钮**（在 ⚙ 左边）：进入编辑模式后每格右上角出现 **×**，点它把这格内容移出
  （只动 `grid_items`，不删智能直达/引擎本身）；再点一次退出。编辑是临时状态，下次唤起自动复位。
- **翻译格子真的能翻译了**：原来点的是 `document.getElementById('btnTrans').click()`，
  而横条上根本没有这个元素（翻译是 bar_list 成员动态渲染的），所以点了毫无反应。
  现在直连后端命令：翻译 → `trans_start`、识图 → `img_start`、OCR → `ocr_start`、包裹 → 打开包裹菜单。
- **功能图标与横条统一**：新增 `qsFuncIcon()`，网格格子、选择窗口、设置页三处用同一套节点
  （翻译就是翻译那张图，识图就是横条那颗 SVG），不再用 emoji。

### 设置页

- **新增「➕ 附加功能」**：AI 工具、智能直达、抠图、文字识别、翻译、识图搜索、收藏夹、包裹符号
  收进一栏，用组内胶囊切换；顶栏从 16 颗按钮降到 8 颗。
- **「备份」并入「数据」**、**「帮助」并入「关于」**，各自带组内导航；`qs://goto-tab`
  收到子页名时会自动打开所属分组并定位到那一项（横条和引擎面板的"设置…"跳转照旧可用）。
- **网格页外观改成紧凑排布**：6 个数字框（行/列/宽/高/间距/圆角）一行排完，不再各占一行。
- **去掉「格子内容」里的搜索框 + 添加按钮**，换成：`＋ 添加内容` 打开选择窗口；
  并在**引擎行**、**智能直达行**、**包裹符号页**上直接提供「加到网格页 / ＋网格」（再点一次移除）。
- **选择窗口**：顶部搜索**真的过滤**（引擎名、智能直达名、附加功能名），按
  「附加功能 / 智能直达 / 引擎」分组，图标取自设置页同一套节点，已添加的项标「已添加」。
- **包裹符号独立入口**：`附加功能 → 包裹符号`，列出 12 组符号，并可一键「添加到横条 /
  添加到网格页」。`@wrap` 升为一等横条成员（可拖、可移出、可放进网格页）。

### 工程

- `config::BAR_WRAP = "@wrap"`；`toggle_bar_engine` 放行它（和 `@ocr/@trans/@img` 同一套规则）。
- 新增 `window.qsFuncIcon()`（shared.js）；网格哨兵表补 `@wrap`，点击走 `runGridFunc()`。
- 设置页新增 `TAB_GROUPS / SUB_TO_GROUP / showPane() / afterShow()`，把原来散在点击回调里的
  按需初始化收拢到一处；`renderPickBody` 的搜索是真正的过滤。
- 修复一个自己写出来的坑：按 `data-pane` 切分重排 HTML 时，`general` 分页没有 `hidden`
  属性，正则漏掉它导致整段分页被写空 —— 已改成可选 `hidden` 并加断言，同时从内嵌 UI 恢复了文件。

### 验证

- `cargo test`：395 通过 / 0 失败 / 2 忽略
- 横条：包裹按钮出现、`@wrap` 成员可渲染、点它弹出 12 组菜单
- 网格页：⚙ + ✏️ 两颗按钮；编辑模式出现 7 个 ×，点一个 7 → 6；退出后状态复位
- 翻译格：点击后真的开出 `trans.html`（日志 `trans: ready -> show`）
- 设置页：顶栏 8 个（general/look/grid/scope/engines/extras/data/about）；
  附加功能 8 个胶囊；包裹页 12 组符号；「添加到网格页」后 `gridItems` 含 `@wrap`
- 选择窗口：分组「附加功能……」「引擎（768）」；搜「百度」→ 21 条、首项百度
- 主题：切到深色 → 预览舞台 `data-dark=1`、iframe 内 `.stage.qs-dark` 生效

---

## v2.5.0 — 2026-10-30

新增**包裹符号**：选中文字后一键套成一对符号，再点一次拆掉。

### 包裹符号

- **12 组常用符号**：双引号 `“”`、单引号 `‘’`、直角引号 `「」`、书名号 `《》`、
  单书名号 `〈〉`、圆括号 `（）`、方括号 `[]`、花括号 `{}`、方头括号 `【】`、
  英文双引号 `""`、英文单引号 `''`、反引号 `` `` ``。符号表由后端 `wrap_pairs` 下发，
  前端不再另抄一份。
- **入口**：横条右侧新增 `[ ]` 按钮（**有选中文字时才出现**，与 🔗 / 📁 / 📄 同一口径），
  点开是一张 12 格符号菜单；菜单开着时按 **1–9** 直选第几组。
- **包 / 拆 / 换 / 去重**（`wrap_apply`，纯函数 + 单测）：
  - 没被包过 → 包一层；
  - 已经用**同一组**包着 → 拆掉，**套了几层一次拆干净**（这就是去重）；
  - 外面包着**别的**符号 → **换掉外层**，不会叠成 `“《…》”`；
  - 首尾空白/换行保留在符号**外面**；只有一半符号不算"包过"，照常包一层。
- **无选中内容**：按钮不出现；若通过其它路径触发，提示「先选中一段文字，再来包符号」，
  不会产出 `“”` 空壳。
- **结果交付**：变换结果**立刻复制到剪贴板**，菜单头部显示「当前：…」，底部说明下一步；
  横条提示条同步给一句「已包裹（已复制）」。剪贴板被占用时明确提示没复制成功。
- **交互一致性**：菜单与引擎面板互斥（不会两块同时铺开）；菜单开着时 **Esc 只收菜单**
  不关横条；换选另一段文字会自动收起菜单，避免包裹到上一段内容上。
- 菜单是 `.bar` 的兄弟节点（走文档流），窗口由 `pushLayout` 撑开 —— 和引擎面板同一套，
  没有新增窗口。

### 工程

- 新增命令：`wrap_pairs`（符号表）、`wrap_text`（变换 + 写剪贴板）。
- 新增 CSS：`.wrapmenu` / `.wm-*` / `.ico.qs-wrap`（线框 SVG 图标，跟随主题色）。
- 新增单测 `wrap_toggles_swaps_and_dedupes`：包 / 拆 / 多层去重 / 换外层 / 对称符号 /
  单字符对 / 首尾空白 / 半对 / 空串 / 未知类型，共 12 组断言。

### 验证

- `cargo test`：**395 通过 / 0 失败 / 2 忽略**（新增 1 条包裹逻辑用例）
- 实测（真实进程 + CDP）：
  - 按钮显隐：有文字显示、空白文字隐藏；
  - 菜单 12 组，窗口高度 66 → 319 自动撑开；
  - 包：`人工智能` → `“人工智能”`；换：→ `《人工智能》`；拆：→ `人工智能`；
  - 方括号 `[人工智能]` → 花括号 `{人工智能}` → 再点拆回 `人工智能`；
  - 数字键 `1` → `“人工智能”`；
  - `Esc` 只收菜单（横条仍在、窗口高度回到 66）；
  - 后端返回 `copied=true`（剪贴板写入成功）。

---

## v2.4.0 — 2026-10-30

网格页从"能用"变成"能自己配"；设置里多了一栏和它长得一模一样的实时预览；智能直达按类型自动配图标。

### 网格页（点快捷键盘出来的格子面板）

- **新增 ⚙ 设置按钮**：网格页右上角，点一下直接跳到「网格页设置」（顺手把横条收起来，
  避免两层浮层叠着）。
- **空位可点**：点空白格子弹出「添加内容」面板，分三组 —— **内置功能**（文字识别 / 翻译 / 识图）、
  **智能直达**（列出你的入口，带真实图标）、**引擎**（全部引擎，可搜索）。选一项就填进那一格，
  落库走和其它改动同一条 `set_grid_items`。
- 空位从"装饰性占位"改成 `+` 虚框，能加东西的地方一眼看得出来。

### 设置：新增「网格页设置」分页

- **「外观」→「横条外观」**（改名，免得和网格页外观混淆）。
- 原「通用」里的网格卡片整体搬进新分页，并拆成四块：
  - **实时预览**：一个 iframe 加载**网格页自己的 bar.css + 同一套 DOM**，所以布局、尺寸、
    间距、圆角、颜色、阴影与真弹出来的**逐项一致**（实测计算样式完全相同）。
    改任何一项立刻反映，不用保存也不用重启。
  - **外观**：行 / 列 / 格子宽高 / **间距（新）** / **格子圆角（新）**。0 也是合法值。
  - **功能**：**启用网格页（新）**、**点空白格子可添加（新）**、
    **点格子行为（新）**（有文字就搜 / 总是打开首页）、快捷键与快捷键自检。
  - **格子内容**：原样保留（拖拽排序、从横条导入、清空）。
- 外观改动 `input` 即时刷新预览、`change` 防抖 350ms **自动落库**；功能开关点一下立即生效。
  按钮「保存外观」仍保留，「恢复默认」一键回到 3×3 / 104×76 / 间距 8 / 圆角 12。

### 智能直达

- **设置里的「直达」统一改名为「智能直达」**（分页名、标题、空状态、提示文案全部同步）。
- **按类型的默认图标**：网址=地球、文件夹=文件夹、软件=程序自己的图标（抠 exe）、
  文本=文档行、图片=相框、视频=播放器、音频=音符、PDF、压缩包、代码、Office 文档、其他=通用文件。
  图标是**主题跟随**的内联 SVG，亮暗两套自动切换；用户自定义的图标永远优先，随时可换/清空。
- 类型由后端 `go_icon_kind()` **按目标实时算**（先判目录，再看扩展名），不进配置 ——
  所以把 `.txt` 改名成 `.mp4` 之后图标会自己跟着变，也不用给老配置做迁移。

### 工程

- 新增配置：`grid_gap` / `grid_radius` / `grid_enable` / `grid_click` / `grid_allow_add`，
  全部 `serde(default)`，老配置读进来就是默认值。
- 新增命令：`set_grid_behavior`；`set_grid_size` 增加可选的 `gap` / `radius`（老调用方不受影响）。
- 网格载荷补 `gap` / `radius` / `click` / `allowAdd`；`config_view` 与 `apply_view` 一并覆盖，
  备份 / WebDAV 同步 / 导入导出自动带上，恢复时对非法值做夹取。
- 新增 `ui/gridpreview.html`（预览页，随前端一起内嵌进 exe）。

### 验证

- `cargo test`：**394 通过 / 0 失败 / 2 忽略**
- 默认值：间距 8、圆角 12、启用、点击 auto、空位可加
- 图标类型实测：`示例网址=url`、`测试文件夹=folder`、`文本=text`、`图片=image`、
  `视频=video`、`音频=audio`、`文档=pdf`
- 网格页：⚙ 按钮存在且点击后跳到「🧩 网格页设置」；空位可点，面板三组共 771 条可选
- 添加：面板里选一项 → `gridItems` 7 → 8
- 预览一致性：真网格与预览的 bar/cell/label/icon 尺寸、内边距、圆角、背景、文字颜色
  **逐项相同**（360×393 面板、104×64 格子、12px 圆角、30×30 图标）
- 实时性：改行数 4 + 间距 14 → 预览立刻变成 12 格 / 14px，1.2s 后配置已落库
- 停用：预览整体压到 0.45 并提示，`gridEnable=false` 已保存

---

## v2.3.1 — 2026-10-30

网格页的三处体验问题：**Ctrl+C 唤不出来**、**格子名看不懂**、**选中文字没带进去**。

### 修复

- **Ctrl+C 无法唤出网格页**：快捷键分支原来复用了 `trigger_allowed(None)`，
  它的第一件事是 `foreground_is_ours()` —— 只要横条/网格自己在前台就直接拒绝。
  而用户按快捷键的时机经常正是"横条刚弹出来、焦点还在我们窗口上"，于是按了没反应。
  现在快捷键只受**「暂停」**和**黑名单**约束：主动按键是明确意图，不该被"前台是谁"影响。
  （实测自检里 `foregroundIsOurs=true`，旧逻辑在这一步就返回了。）
- **格子文案看不懂**：`@ocr` / `@//ocr/` / `@trans` 这类内部哨兵会原样显示。
  新增统一的名称解析 `qsDisplayName`：`@app:` / `@go:` / `@fav:` 取条目真实名字，
  固定哨兵翻成中文（OCR → 文字识别、翻译、识图、分隔线），其余剥掉 `@` 与斜杠；
  设置页的格子列表同时显示可读名 + 原始名小字，方便对照。

### 改进

- **选中文字自动带入网格**：取字顺序改为「剪贴板（归属可信）→ 最近一次划选（2 分钟内）」。
  划完字直接按快捷键、没走 Ctrl+C 复制的情况，也能拿这段文字去搜；
  超时不认，避免把很久以前的内容当成本次意图。
- 格子悬停提示按有没有文字分别显示「点一下用这段文字搜索」/「点一下打开首页」。
- 新增 **`grid_diag` 接口 + 设置页「快捷键自检」按钮**：一次把"组合键解析结果 /
  总开关 / 是否暂停 / 当前程序是否被黑名单挡住"摊开说清楚，不用去翻日志。

### 验证

- `cargo test`：394 通过 / 0 失败 / 2 忽略
- 自检：`{"hotkey":"ctrl+c","ok":true,"parsed":{"vk":67,"vkHex":"0x43"},"triggerCopy":true,"paused":false,"foregroundAllowed":true,"foregroundIsOurs":true}`
  —— 最后一项为 true 时，旧逻辑必然拒绝，正是本次修复点
- 文案：`@//ocr/` → **文字识别**、`@trans` → **翻译**、`@img` → **识图**
- 带字搜索实测日志：
  `open_search: engine=百度 种类=search 前端文本=Some("量子纠缠是什么") 来源=前端传入 实际查询="量子纠缠是什么"`

---

## v2.3.0 — 2026-10-30

**两种弹层彻底分开**：选中文字弹的还是原来那根细横条；**按键（默认 Ctrl+C）弹出的是网格页**。

### 网格页（设置 → ⚙️ 通用 → 「网格页（Ctrl+C）」）

- **独立界面**：网格面板按行列排格子，和划词横条的样式、内容、配置完全分开，互不干扰。
- **行列可调**：1–10 行 × 1–10 列（3×3 / 3×4 / 4×4 都行），**单元格宽高也能调**
  （宽 40–260 px、高 40–200 px）。
- **内容独立**：格子内容是一份**单独的列表**，与横条成员分开配置；可逐项添加、
  也可「从横条导入」。列表里**按住任意一项上下拖动即可排序，松手立刻保存**。
  格子数 = 行 × 列，多出来的不显示，空位画成虚线框。
- **快捷键可完全自定义**：默认 `ctrl+c`，可改成 `ctrl+shift+g` / `alt+space` 等；
  改了之后 **Ctrl+C 不再唤起它**。与「收藏夹热键」「Ctrl+Alt+O 框选识别」冲突时
  直接提示并拒绝保存。
- **主题跟随横条**：格子配色全部走横条的 CSS 变量（亮 / 暗 / 跟随系统），不需要单独配色。
- **点格子的行为**：剪切板里已有文字就拿去搜，没有就打开该引擎首页；
  也支持放 `@ocr` / `@trans` / `@img` 与直达、外部软件、收藏夹这类哨兵项。
- **改动立即生效**：改完不用重启，设置里的「预览」可以马上看效果。

### 语义变化（请注意）

- **Ctrl+C 不再弹出文字横条**，改为弹网格页。想要"复制也弹文字横条"的老行为，
  目前没有对应开关 —— 这是按"两种触发方式内容与样式必须区分"的要求做的取舍。

### 修复

- **快捷键冲突检查漏判**：一开始把「Ctrl+Alt+O 是 OCR 保留键」那条写在了
  `if let Some(fav_hotkey)` 里面 —— 用户没设收藏夹热键时整段被跳过，`ctrl+alt+o`
  照样能存进去。现在两条独立判，实测能正确拒绝。

### 工程

- `Config` 新增 6 个字段：`grid_hotkey` / `grid_rows` / `grid_cols` / `grid_cell_w` /
  `grid_cell_h` / `grid_list`，外加一次性播种标记 `grid_seeded`。
  升级上来的用户第一次按 Ctrl+C 会自动把横条成员抄一份过去（只播一次），
  之后「清空」就是真的空。
- 新命令：`grid_config` / `set_grid_size` / `set_grid_hotkey` / `set_grid_items` /
  `grid_import_bar` / `grid_preview`。
- 网格参数随 `config_view` 进出，备份 / WebDAV 同步 / 导入导出自动覆盖；
  `apply_view` 恢复时对行列、单元格尺寸做范围夹取，非法快捷键丢弃。
- 横条窗口复用同一套尺寸上报（`layout_bar`），没有新增窗口，定位 / Esc 收起 /
  点外面收起全部沿用原逻辑。

### 验证

- `cargo test`：**394 通过 / 0 失败 / 2 忽略**
- 默认配置：3×3、格子 104×76、快捷键 `ctrl+c`，内容自动从横条播种
- 网格实测：9 格（2 个空位）、改 3×4 后 12 格且单格宽 120px、窗口随内容撑开
- 内容：`['百度','必应','@ocr','必应']` → 去重后 3 项，格子按顺序渲染
- 快捷键：`ctrl+shift+g` 保存成功；`ctrl+alt+o` 与 `这不是键` 均被拒绝并给出原因
- 设置页：表单回填正确、内容列表可拖动（`draggable`）、改尺寸即时生效、拖拽后顺序持久
- 主题：浅色文字 `rgb(30,32,39)` / 深色 `rgb(236,237,241)`，格子配色跟着主题变
- 互不干扰：走文字横条时 `#bar` 不带网格类、网格格子为 0、引擎 9 个正常显示
- 持久化：重启后 4×4、格子 120×80、排序结果全部保留

---

## v2.2.0 — 2026-10-30

新增**智能直达**：把常用的软件、网址、本地文件收进横条，点一下就打开 —— 只需要录一个地址。

### 智能直达（设置 → 🎯 直达）

- **一条输入自动判类型**：`http(s)://` 或域名形态 → 网址（缺协议自动补 `https://`）；
  展开 `%VAR%` / `~` 后文件存在 → 按扩展名分软件（exe/lnk/bat/cmd/msi/com/appref-ms/ps1）
  或文件；只写裸名字（`notepad`）→ 走 `PATH` 查找。
- **保存前校验**：网址检查形态并尝试抓标题，软件/文件检查路径是否真的存在；
  不通过就把原因直接说出来，不存"点了没反应"的空壳。
- **备注自动填充**：网址抓 `<title>`（3 秒超时，失败退回域名且**不阻止保存**）、
  软件取程序名、文件取文件名；三条都可手改。
- **图标**：留空用默认（软件自动从 exe 抠图，网址/文件用首字徽标）；也可选本地图片，
  或填图片地址 —— 填地址时会把图**下载并内嵌**进配置，断网/图床失效都不影响显示。
- **固定到横条**：横条上多一格，点一下直接打开；打不开时横条提示位给出原因。
- **管理**：编辑（改名称/备注/目标/图标，改目标会重新识别校验）、删除（连横条那一格一起收）、
  上移/下移、试一下。上限 200 条。
- **异常提示**：路径失效、目标重复、图片取不到、内部状态异常都有明确话术。

### 同步、备份与导入导出

- 直达入口存在配置的 `shortcuts` 字段里，**跟着整份配置走**：本地备份、WebDAV 同步
  （与其它项同一份文件、同一时机）自动包含，无需单独开关。
- 导出分组新增 **「智能直达」**（链接/路径、名称、备注、图标）。该组**默认不勾选**，
  因为路径会暴露本机目录结构。
- **恢复/导入的容错**：同类型同目标去重（网址忽略结尾斜杠、路径忽略大小写）、
  `id` 撞车丢弃后来者、缺 `id`/缺目标/类型非法整条跳过、空名称用目标顶上、
  超过 200 条只收前 200 条。整段替换，不与旧列表合并。

### 修复

- **横条上的直达格子会被自己的清理逻辑删掉**：`prune_undefined_bar_engines`（r89 加的
  「剪掉找不到定义的引擎名」）不认识 `@go:` 哨兵，把刚固定上去的格子当孤儿剪了。
  现在放行，并补了回归测试（`@fav:` / `@go:` 存活哨兵都必须在，悬空哨兵必须被剪）。
- 载入配置时一并清理指向已删入口的 `@go:<id>`，不留死格子。

### 工程

- `Cargo.toml` 的 `[[bin]] name` 由 `QuickAchieve-lite` 改为 **`QuickAchieve`**，
  构建产物与部署同名，不再出现"两个 exe"的困惑。
- `app.rc` 的 FileVersion / ProductVersion 同步到 2.2.0，`OriginalFilename` 改为
  `QuickAchieve.exe`；`build.rs` 增加构建期对账，版本资源与 `Cargo.toml` 不一致会打警告。
- 新增 `win::resolve_on_path`（`SearchPathW` 封装）、`config::is_go_sentinel` 等。
- 测试 394 通过（新增 2 条：导入容错、导出分组）。

---

## v2.1.0 — 2026-10-30

这一版集中在**划词取词**这条链路上：修掉「选中文字后横条闪一下就没」的根因，把复制取词
收窄成受控动作（不再动用户的剪贴板），并补上「横条显示时按 Esc 立刻收起」。

### 划词与弹条

- **修复：横条弹出后立刻被自动收回（表现为"闪一下没了"）**。看门狗在横条刚显示、
  窗口尚未从屏外 `(-20000,-20000)` 挪到位时，读到了陈旧坐标，算出「指针离横条
  29028px」当场收起；窗口随后仍上屏，留下"逻辑已收起、屏幕上还挂着"的鬼影。
  现在加两道保护：显示后 **600ms 宽限期**内不做收起判断；矩形整个落在虚拟屏幕外时
  视为陈旧坐标、不收起。
- **拖选即使没取到文字也弹条**（空条，带 OCR / 识图入口）。此前「没取到文字就不弹」
  会把"浏览器里选中了却没反应"这件事变成完全无声的失败。该开关现在只约束**点击**，
  点一下仍不弹，防误触行为不变。
- **双击选词、Ctrl+A 全选也算选中**：触发不再只认位移 >4px 的拖拽。
- **常规流程不再调用 OCR 兜底**：OCR 只在主动点 OCR / 识图时执行。此前浏览器里
  UIA 读不到选区会转截屏 OCR，一次兜底可能卡住十几秒，期间后续划选全被丢弃。

### 剪贴板

- **复制只在两个条件同时成立时执行**：① 横条已出现；② 选中文字没被捕获。
  顺序固定为「先弹条 → 再判断 → 最后才复制」，取到文字时一次复制都不会发生。
- **快照失败就不发 Ctrl+C**：剪贴板被别的程序占着时（微信常见），宁可这次取不到字，
  也不覆盖用户原本复制的内容。
- 还原走 `restore_if_unchanged`：这期间剪贴板被用户改过就放弃还原，不覆盖新内容。
- 复制通道有界化：首轮 700ms，失败隔 60ms 再试 500ms，**总上限 1.2 秒**
  （原实现最坏可占住取词 4.5 秒，期间连划几次都没反应）。

### 取词通道

- 编辑控件 / UIA 都拿不到时，**回退到复制通道**（模拟 Ctrl+C 读剪贴板后立即还原）——
  这是浏览器里能取到字的前提。

### 交互

- **横条显示时按一次 Esc 立刻收起**。仅在横条可见时生效；框选遮罩、拾取器、
  识别结果窗开着时 Esc 仍归它们处理，不会被横条截胡；横条没显示时按 Esc 无任何动作。

### 工程

- 清理确认无引用的死代码（`box_err`、`window_op`、`reg_window_op`、`trayhost::remove`）；
  Tauri 兼容层保留接口面并加模块级说明（`Manager`/`App` 的方法属于 trait 必需项）。
- 新增自检入口，便于长期回归：
  - `QuickAchieve.exe --esc-probe`：弹条 → 发 Esc → 断言已收起 → 再发一次断言无动作
  - `__probe_clip_restore`：复制改动剪贴板后能否原样还原
  - `__probe_bar_stays`：横条弹出 1.2 秒后是否仍在
  - `__probe_post_copy`：「先弹条后复制」的顺序与分支

### 已知取舍

- 浏览器（Chromium 默认不开放选区读取）没有扩展直读时，只能走复制取词；它会**短暂
  改写剪贴板再还原**。还原时若被别的程序抢占，剪贴板内容可能停留在选区文字上。
- 在网页里拖动（滚动条、图片）也可能弹出一条空条；空条会自动收起，也可按 Esc 立即收起。
- 密码框、管理员权限窗口受系统限制，任何通道都取不到文字。

---

## v2.0.0 — 2026-10-30

这一版把程序从 Tauri 运行时换成**原生宿主（wry + 系统 WebView2）**，体积大幅下降；
同时把图标体系做了一次彻底的一致性整理，并补齐了面向用户的文档。

### 程序与体积

- 可执行文件 **13.46 MiB → 6.68 MiB**（单文件）。
- **前端改为压缩内嵌**：`ui/` 共 4.36 MB（文本 1.82 MB + 图标 2.54 MB），整包 deflate 后约
  1.85 MB 写入 exe；运行时首次访问解压一次到内存（几十毫秒），之后查表。
- 移除「找不到 `ui/` 就回退到开发者本机绝对路径」的兜底 —— 那条路会让发布出去的单文件 exe
  在别的机器上直接白屏。
- 保留 exe 同级 `ui/` 目录作为**开发期覆盖**：改了样式丢进去即可生效，不必重编译。

### 图标

- 8 个品牌自定义图标（百度 / Google / 知乎 / 淘宝 / 京东 / 天猫 / 小红书 / 豆瓣）**全局一致生效**。
- 修复中文文件名图标 404：自定义协议此前未做百分号解码，`data/icons/百度.png` 这类请求
  一律失败（表现为"只有英文名的图标能显示"）。
- **清理 15 个不再被引用的资源**：8 个被 png 取代的旧版 svg、5 个已下线引擎的图标、
  `trans.png` / `imgsearch.png`（自 v1.5.19 起已 base64 内嵌）。
- 同步修正 5 处指向已删文件的过时注释。清理后：**402 个图标文件 / 402 处引用 / 0 孤儿 / 0 缺失**。
- **自定义图标跨版本自动继承**：便携版首次启动从旧安装读取图标覆盖表（只搬图标，
  密钥 / 引擎 / 快捷键不迁移）。

### 数据兼容

- `Config` 结构 **99 个字段与原版完全一致**，无缺失、无多余、无类型差异。
- 加密实现与旧版**字节级一致**（`qsEnc` 信封 + Argon2id + DPAPI）。
- 1.5.x 的 `config.json`、`.QuickAchieve` 备份、WebDAV 数据均可直接读取与恢复；
  实测从旧备份恢复到全新目录，**19 项配置指纹完全一致**。
- 数据目录位置不变（`Quick Achieve data` / `Quick Achieve back`），覆盖 exe 即可升级。

### 默认值调整

- OCR 默认引擎改为**本地引擎**（在线引擎按量计费，避免静默消耗额度）。
- 「同时识别」列表默认留空，不再自动兜底到付费引擎。

### 文档（本次新增与变更）

| 文档 | 变更 |
|---|---|
| `README.md`（线上介绍页） | **全量重写**：体积与架构说明、功能一览、下载安装、快速上手、设置页 14 个分页、数据安全、从 1.x 升级、构建与自动更新测试、仓库结构、文档索引 |
| `README.en.md` | **新增**。与中文版章节一一对应，含全部表格与链接 |
| `docs/HELP.md` | **新增**使用帮助：安装与首次运行、触发方式、OCR / 翻译 / 识图、收藏夹、自定义图标、备份与恢复（含备份密码）、数据目录、常见问题、卸载、反馈 |
| `docs/HELP.en.md` | **新增**英文帮助，与中文版结构一致 |
| `CHANGELOG.md` | **新增**本文件：当前版本详细条目 + 历史版本一览 |

### 工程修复

- 测试目标因 `include_str!("../ui/bar.css")` 引用了本仓库不存在的文件而**整体编译失败**，
  改为运行时按源码树解析；此前整套单元测试一条都跑不了。
- 修正两处测试漂移：`bar_need_text` 默认值随便携开关分叉；主线程阻塞检查误伤 `__probe_*` 探针。
- `quick_search` 引擎表中 8 个品牌条目的图标解析路径统一。

### 验证

- `cargo test`：**393 通过 / 0 失败 / 2 忽略**。
- 402 个图标资源逐个请求：**全部 200**。
- 空目录只放 exe 启动：页面与图标全部正常（验证内嵌生效）。
- 旧版备份恢复：19 项配置指纹一致；未填备份密码时正确拒绝且不破坏本地数据。

---

## 历史版本

| 版本 | 日期 | 摘要 |
|---|---|---|
| v1.5.22 | 2026-10-29 | 修「选到文字也不弹」：取词作废改看用户输入 |
| v1.5.21 | 2026-10-29 | 修横条「一出现就半透明」，新增渐隐延迟 |
| v1.5.20 | 2026-10-29 | tab 图标明暗修复 + 主题系统重构 |
| v1.5.19 | 2026-10-28 | 翻译 / 识图默认图标换为用户指定图并全部内嵌 |
| v1.5.18 | 2026-10-27 | 翻译流式提速 + 全局审查修复 |
| v1.5.12 | 2026-10-25 | 修「点开更多引擎闪好几次」 |
| v1.5.11 | 2026-10-25 | 更新下载链路调整 |
| v1.5.10 | 2026-10-25 | 版本号对齐 + 发布说明补 SHA256 |
| v1.5.9 | 2026-10-25 | 个人密钥纳入备份与同步 |
| v1.5.8 | 2026-10-25 | 令牌加「验证」「保存」按钮 |
| v1.5.7 | 2026-10-25 | GitHub 令牌：额度 60 → 5000 |
| v1.5.6 | 2026-10-25 | Ctrl+C 无条件弹条 |
| v1.5.5 | 2026-10-25 | 修弹出位置不生效 |
| v1.5.4 | 2026-10-25 | 横条弹出位置可选（文字上方 / 下方） |
| v1.5.3 | 2026-10-23 | 修划词取词认错字 + 窗口最大化右侧空白 |
| v1.5.2 | 2026-10-23 | 双击托盘图标 = 打开设置 |
| v1.5.1 | 2026-10-23 | 外观页重排 |
| v1.5.0 | 2026-10-23 | 横条不再乱弹 + 自动收起 + 设置页拆分 |
| v1.4.4 | 2026-10-23 | 「更多引擎」二级目录改为平铺胶囊 |
| v1.4.3 | 2026-10-22 | 配置保存不再每次重算 Argon2 |
| v1.4.2 | 2026-10-22 | 修「更多引擎」搜不到引擎 |
| v1.4.1 | 2026-10-22 | 修「自动备份恢复不了」 |
| v1.4.0 | 2026-10-22 | 数据迁到 exe 同级目录（`Quick Achieve data`） |
| v1.3.10 | 2026-10-22 | 划词选网址不弹按钮（OCR 噪声） |
| v1.3.8 | 2026-10-22 | 选中网址不弹按钮 + 选中文件直接搜 |
| v1.3.7 | 2026-10-21 | 默认 / 磨砂主题下不再显示刷新帧率 |
| v1.3.6 | 2026-10-21 | 百度识图提速 + 划词判拖选 |
| v1.3.5 | 2026-10-21 | 修「更新后全部设置丢失」 |
| v1.3.4 | 2026-10-21 | 全盘审视：死代码清理 + panic 隔离 |
| v1.3.3 | 2026-10-20 | 快捷键引擎不再强拉后台应用到前台 |
| v1.3.2 | 2026-10-20 | 快捷键引擎点下去没反应 |
| v1.3.1 | 2026-10-20 | 快捷键唤不动全局热键 |
| v1.3.0 | 2026-10-20 | 删除 15 帧档位、更新日志 |
| v1.2.2 | 2026-10-19 | 玻璃渲染限帧（空闲 CPU 27% → 1%） |
| v1.2.1 | 2026-10-19 | 修横条图标悬停外框圆角不一致 |
| v1.2.0 | 2026-10-19 | 全盘审计优化 + 自动更新 + 内置图标 |
| v1.1.1 | 2026-10-18 | 运行库改直下 dll，模型自托管 |
| v1.1.0 | 2026-10-18 | 许可改为 PolyForm Noncommercial |
| v1.0.0 | 2026-10-18 | 首个版本 |
