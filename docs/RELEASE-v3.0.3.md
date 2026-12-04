# Quick Achieve v3.0.3

> 一轮「架构 + 安全 + 资源」整改：`main.rs` 按域拆成 11 个模块、内嵌页加上 CSP、
> 配置写盘改异步去抖、前端在构建期 minify、旧副本不再无限累积。
> 界面行为与配置格式一字未变，覆盖 exe 即可升级。

**SHA256: 8C159504EC3AF2194BFDEEB6E8F2429C511E7BA5ABE006EF827088A836D1B90C**

## 架构：`main.rs` 按域拆分

- `main.rs` 24081 → **18600 行（-22.8%）**，顶层项 662 → 503。
- 新增 11 个按域模块共 5631 行：`bar_items` / `fav_cmds` / `custom_engines` /
  `icon_cmds` / `ai_matting_cmds` / `img_tools` / `shortcuts` / `export_cmds` /
  `update_cmds` / `settings_misc` / `tray_cmds`。
- 233 个命令里 87 个已分散到模块；**命令签名与前端调用一字未改**。
- `qa-macros`：`generate_handler!` 支持 `mod::cmd` 路径（原来只认路径最后一段，
  命令搬进模块就注册不上）。
- `tools/check-cmd-map.js` 改为扫 `src/` 下全部 `.rs`，并输出按文件的命令分布
  （拆分后"前端 invoke 的命令后端都有"这条闸门仍然成立）。
- `settings_view.rs` / `settings_apply.rs` 里对 `go_icon_kind` / `go_same_target`
  的 `crate::` 引用跟着搬到 `crate::shortcuts::`。

## 安全：内嵌页 CSP

WebView 里挂着一座 234 个命令的 IPC 桥（含 `reset_all` / `import_config` /
`restore_backup_file` / `open_app`）。所有窗口只加载 `qs://localhost/` 的内嵌页、
从不加载远程内容，所以此前没有实际攻击面 —— 但那也意味着**任何一处
`innerHTML` 以后漏了**都会立刻变成「网页上的一段文字 → 任意本地命令」的提权。
CSP 把它降级成"某个图标不显示"。

- `script-src 'self' <14 个 sha256>` —— 13 个页面共 14 段内联 `<script>` 块
  （约 4800 行）。hash 在运行时从内嵌表算，**改脚本不用手工同步任何清单**。
  没有用 `'unsafe-inline'`（那等于对注入的 `<script>` 完全放开）；全仓 0 处
  `eval` / `new Function` / `document.write` / `setTimeout("字符串")`、
  0 处 `on*=` 内联事件，所以也不需要 `'unsafe-eval'` / `'unsafe-hashes'`。
- `style-src 'self' 'unsafe-inline'` —— 11 个页面有内联 `<style>` 块、12 处
  `style="…"` 属性，必须放开（`el.style.x = y` 走 CSSOM，本就不受 CSP 管）。
- `img-src 'self' qs: data:` / `font-src 'self'` / `connect-src 'self' qs:` ——
  全仓 0 处 `@font-face`、0 处 XHR / WebSocket / sendBeacon / 外链资源。
- `frame-src 'self' qs:` + `frame-ancestors 'self'` —— 设置页用
  `<iframe src="gridpreview.html">` 做网格预览。**这两条是一对**：CSP 头加在
  每一个响应上，`frame-ancestors 'none'` 会让 `gridpreview.html` 拒绝被设置页
  嵌进去，预览直接空白（这一版踩过这个坑）。

## 性能：配置写盘改异步去抖

- 设置改动不再在调用线程上序列化 / 加密 / 写盘 / 轮转备份：调用方只克隆一份
  配置放进槽里就返回，其余交给一条进程级写盘线程。
- **去抖窗口 200ms**：低于 100ms 拖滑块仍会写出好几份，高于 500ms
  "改完立刻关窗口"的风险窗口太大。
- 槽里三个字段：`pending`（后来的顶掉前面的，天然去抖）、`busy`、`want`。
  `flush` = 跳过等待立刻写（退出前 / 要读磁盘前）；`drain` = 丢掉排队中的快照，
  只等写盘线程把手头那份写完（同步写盘前调）。
- 调用方**必须攥着 `cfg.lock()`** 调它（现有 52 处都是）：只有那样"克隆顺序"
  才等于"配置被改的顺序"，槽里留着的才一定是最新状态。
- 探针模式与锁写状态照旧走同步 `save()`；落盘真失败时 `note_save_error`
  照样弹托盘气泡 + 写日志。

## 资源：构建期前端 minify

- 新增 `tools/minify-ui.js`：词法级去注释 + 去行尾空白 + 去空行，**保留全部
  换行**。实测激进策略（变量重命名 / 跨行合并）收益相同 —— 收益主要来自注释，
  所以选零 ASI 风险的保守做法。
- `build.rs` 集成：node 不可用或 minify 失败时**原样内嵌**，构建不中断。
- 前端 3.38 MB → 2.75 MB，deflate 后 1.54 MB → **1.24 MB（净省 300 KB / 19.5%）**。

## 清理：旧副本不再无限累积

- `sweep_leftovers()` 挪到**启动时**跑（替换那一刻旧 exe 还被本进程占着，删不掉；
  下次启动它已经空闲）。删不掉也只是留一个文件下次再试，**绝不因清理失败影响启动**。
- 认三种名字：`.old` / `.new`（更新器自己的一次性残留，无条件删）与
  `.old-<版本>`（手工部署的回退副本，**保留最近 2 份**，更旧的删）。
- 起因是实测：`D:\software\myself\` 里躺着 `QuickAchieve.exe.old-3.0.0` 与
  `…old-3.0.1` 两份（7.8 MB × 2），旧逻辑只认精确名 `.old` / `.new`，
  于是它们**永远清不掉**，一个版本一份无限累积。
- 新增 `tools/deploy.ps1`：回退副本统一命名 `<exe>.old-<版本>`（与
  `sweep_leftovers` 同一个口径）、先写临时文件再原子改名、目标 exe 被占用时
  明确报错而不是静默留一个坏文件。

## 其他

- `crypto.rs`：密钥缓存生产仍为进程级单条（用户只有一个备份密码，缓存更多
  只是白占内存），测试改线程局部；抽出 `cached_key` 内核让两条路共用同一份
  逻辑 —— 否则两处各写一遍，测试绿了也证明不了生产那一份。
- 182 个一次性探针脚本归档到 `tools/archive/`（同步修正 `__dirname` 深度）；
  `.gitignore` 补上归档区与 `tools/csp-probe/` 的输出口径（只入库脚本）。
- 新增 `tools/csp-probe/`（CSP 运行时验证）、`tools/h3-mem-probe.js` +
  `tools/_ws-tree.ps1`（H3 收益前提复测）。
- 顺手清掉 `win.rs` 三处 `unused_unsafe`、`screencap.rs` 一处未用变量。

## 升级说明

- 从 v3.0.2 覆盖 exe 即可，**配置格式未变**。
- 首次启动会清理 `QuickAchieve.exe.old-<旧版本>` 之类回退副本，只留最近 2 份
  （当前版 + 上一版）。想留更多就自己先拷走。
- 内嵌页现在带 CSP：改 `ui/` 里的内联 `<script>` 不用手工同步 hash（运行时算）；
  但**新增外链资源**（CDN 图片 / 字体 / 脚本）会被 `img-src` / `font-src` /
  `connect-src` 拦掉 —— 页面只该用 `qs://localhost/` 下的东西。

## 验证

- `cargo clippy --all-targets -- -D warnings`：零警告，退出码 0。
- `cargo test -- --test-threads=1`：**546 passed / 0 failed / 2 ignored**。
- `node tools/check-all.js`：UI 金丝雀 874/874、页面冒烟 56/56、命令表一致、
  英文残留 4（允许 5）、设置项问题 0（允许 0），退出码 0。
- **minify 后的前端**再跑一遍 `check-all`：同样 5 套全绿（跑过两次）；
  12 个 JS 全部通过 `vm.Script` 语法自检。
- **CSP 实测**（`tools/csp-probe/`，Edge headless `Edg/158.0.4370.45` + 真实
  `ui/*.html` + 现算的真实 CSP 头，与 WebView2 同一 Chromium 内核）：
  13 个页面全部「CSP 违规 0 条 / 页面报错 0 条 / 桥在」；8 项判定全绿 ——
  注入脚本（`AddScriptToExecuteOnDocumentCreated`）与 `ExecuteScript` 不受页面
  CSP 约束、14 个 hash 全部命中真实页面、未授权内联脚本与 `on*` 事件被正确拦下、
  外链脚本走 `'self'` 正常放行。
- 拆分与 minify 每一步都过三道门槛（clippy / cargo test / check-all），
  拆分用行号映射状态机逐步自证（原始行号 → 当前行号逐行比对内容）。

## 已知问题

- **本轮没有真机端到端**：执行环境没有桌面会话，WebView2 建不出窗口。因此
  CSP 是用 Edge headless + 真实 `ui/` + 真实 CSP 头验的，**不是**走 wry 的
  `qs://` 协议处理器；异步写盘只有单测 + 静态死锁核查（写盘线程自己调 `save()`
  会自等，这条路有标记防住）；minify 产物过了 jsdom 两套自检但没在真机上跑过。
  升级后建议人工看一眼设置页、OCR、翻译、区域截图这几个内联脚本最多的页面。
- **H3（设置页「全部引擎」虚拟滚动）没有做**。先复测了收益前提：铺满全部引擎
  （756 行 / 631 张图标）时 DOM 节点 16905 → 29310（列表占 12405），但
  **JS 堆只 +1.5 MB**（14.6 → 16.1 MB）。2026-11 那份「+150MB」的数据早于
  `iconNode()` 的 `loading="lazy"` + `decoding="async"`，前提已经过期。
  整棵进程树的 WS / 私有页还没量（`tools/h3-mem-probe.js` 需要桌面会话），
  在拿到当前数字之前不动滚动 / 拖拽 / 字母索引。
- 执行环境的沙箱把 `schtasks.exe` 列入 Program Blacklist，`autostart` 里走
  「计划任务查询」的那条路在本轮测试中没有被真正执行到（用例本身容忍，
  546 项仍全绿）。
