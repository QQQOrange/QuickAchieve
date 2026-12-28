# Quick Achieve v3.0.10

> 这一版把 v3.0.9 之后剩余的几项收尾补齐：修掉**「旧 exe 改名成 `.old-*` 回退副本后、
> 运行中的旧进程看磁盘版本永远和自己一样 → 永不交班」**的根因；「跟随页面」自动取色
> 不再在弹出路径上同步抓屏，改由后台线程判定后补发主题；把设置页 / 横条里最后一批
> 硬编码色值收进 `theme.css` / `bar.css` 的语义令牌，并在主题一致性检查脚本里加了防回潮断言。
> 配置格式未变，覆盖 exe 即可升级。

**SHA256: C0A44FC1723541750733D674CEA8AE011E8340EBF2475326FE22A44B262A46FE**

## 一、binwatch 交班：`.old` 回退副本名还原回原 exe 路径

### 用户看到的

- 部署了新版（文件已换成新版本号）后，旧进程一直「不自己重启」：要等手动退出托盘
  再打开才是新版；
- 日志里没有任何 binwatch 交班记录，看起来像自动更新检测坏了。

### 根因

Windows 允许把**正在运行的 exe 改名**再放新文件到原路径（部署脚本就是这么做的：
旧 exe 改名为 `QuickAchieve.exe.old-3.0.8`，新 exe 拷到 `QuickAchieve.exe`）。
旧进程的 `std::env::current_exe()` 之后仍指向改名后的**旧文件**
（`QuickAchieve.exe.old-3.0.8`），而 `binwatch_tick` 每 20 秒拿它去读文件版本，
读到的自然是「旧进程自己这一版的版本号」—— 与 `RUNTIME_VERSION` 恒等 → 永远判定
「版本一致」→ 永不交班。v3.0.9 部署时实际踩到了这一点。

### 改动

- 新增 `old_backup_original_name(name)`：`QuickAchieve.exe.old-3.0.8` →
  `Some("QuickAchieve.exe")`（只认 `.old` 后缀且前缀必须以 `.exe` 结尾，
  其它带 `.old` 的名字一律返回 `None` 不动）。
- 新增 `binwatch_probe_path(exe)`：`current_exe()` 带 `.old` 后缀时，优先探
  同目录**原名**的 exe（部署后真正生效的那份）；原名不存在再退回探自己。
- `binwatch_tick` 改用 `probe` 去读版本；读不到版本时只记一条日志（每进程一次），
  不再静默返回。
- 新增单测 `回退副本名能还原回原exe名`。

## 二、「跟随页面」自动取色：弹出路径不抓屏，改后台异步判定

### 用户看到的

- 自动取色模式（`theme == "page"`）下，弹出横条偶尔慢半拍：3 秒缓存一过，
  弹出瞬间要等帧间隔抓 3~5 帧屏幕，最坏约 200ms 才出来。

### 根因

`main.rs::current_theme()` 在弹出路径上直接调 `autotheme::detect_cached()`；缓存未命中
就在主线程同步抓屏判定（帧间隔 30~55ms，最多 5 帧）。

### 改动

- `autotheme.rs` 拆出 `cached_for_foreground()`：**只读** 3 秒内的缓存，绝不抓屏；
  `detect_cached()` 改为复用它，未命中才真正 `detect()`。
- `current_theme()` 缓存未命中时先按系统偏好显示，同时调 `warm_autotheme_async()`：
  - 后台线程 `qs-autotheme` 里跑 `detect_cached()`；判出来后作废 800ms 主题记忆
    （`theme_memo_invalidate()`）并向横条补发 `qs://theme`（`reemit_theme_to_bar()`），
    和设置页改主题走同一条补发路径；
  - 1.5 秒冷却（`AUTOTHEME_WARM_COOLDOWN_MS`）+ 在途去重（`AUTOTHEME_WARMING`），
    避免视频/动画画面判不出来时每次弹出都起线程抓屏；冷却逻辑抽成纯函数
    `autotheme_warm_allowed` 并加单测 `自动取色后台判定有冷却期`（含时钟回绕边界）。

## 三、CSS 硬编码色值收敛到语义令牌

### 改动

- `theme.css` 新增令牌（四段齐全：`:root` 浅色默认 / 跟随系统深色 / 强制暗 / 强制亮）：
  - `--accent-2: #7A5AF8`（品牌渐变第二色）
  - `--tag-open-fg / --tag-open-bg`（「打开类 / 已启用」徽标，浅色 `#0E8A6D` / 深色 `#3ECFA5`）
  - `--tag-hot-fg / --tag-hot-bg`（「快捷键」徽标，浅色 `#B45309` / 深色 `#FBBF24`）
- `settings.css`：
  - `.brand .dot`、卡片标题竖条、`.eng-row .eng-ico .badge` 的 `#7A5AF8` → `var(--accent-2)`；
  - `.upd-note-tip`、`.item .nm .kb.open`、`.item .nm .inbar-tag` 及其深色覆盖规则
    合并为一条 `var(--tag-open-*)`；`.kb.hot`、`.hotkey-row .btn.rec`、`.cform-hotrow .btn.rec`
    改走 `var(--tag-hot-*)`；
  - `.eng-tag.warn`、`.exp-row.private`、`.multi-chip.warn`、`.multi-warn`、`.cred-status.bad`
    的 `#d64545` → `var(--danger)` + `color-mix`；`.eng-tag.mode-form`、`.cred-status.ok`、
    `.v-badge` 的 `#1f9d55/#17804a` → `var(--ok)`；`.eng-tag.mode-page/.mode-url` 的
    `#d98b2b/#c07a1c` → `var(--warn)`；`.cred-model-item.sel` 的 `rgba(59,125,255,…)` →
    `color-mix(in srgb, var(--accent) …)`；
  - 删除 `settings.css` 里与 `theme.css` 完全重复的 `--ok/--ok-bg/--warn/--warn-bg` 令牌块
    （单一来源，避免两处漂移）。
- `bar.css`：`.stage` / `.stage.qs-dark` 新增 `--qs-tag-open-fg/bg`、`--qs-tag-hot-fg/bg`、
  `--qs-danger`；`.cell .ck.open/.ck.hot`、`.ico.engine.qs-dead::after`、`.qs-gdel` 改用令牌
  （删除 `.stage.qs-dark .cell .ck.*` 两条单独覆盖规则）。
- `tools/theme-consistency-check.js`：
  - 系统深色与强制暗色逐值比对的键加入新令牌；
  - 新增「浅色默认 / 强制亮色必须定义这些令牌」检查；
  - 新增「settings.css / bar.css 规则体里不许再硬编码已收成令牌的语义色」防回潮检查
    （先剥注释、跳过自定义属性定义行）。

## 四、性能基线

`tools/perf-baseline.json` 仍是 v2.23.42 的实测数据。本次发布构建环境为受限沙箱，
WebView2 窗口无法初始化（启动停在 `bar: 开始建第一个 WebView2 窗口`），
启动到托盘耗时、空闲 CPU 与完整内存数无法可靠测量，因此**未改动基线文件**。
请在真实桌面执行 `pwsh -File tools/perf-baseline.ps1 -Update` 刷新基线。

## 测试与验证

- `cargo test -- --test-threads=1`：591 passed / 0 failed / 3 ignored
  （新增 `自动取色后台判定有冷却期`、`回退副本名能还原回原exe名`）。
- `node tools/check-all.js`：UI 金丝雀 884/884、页面冒烟 56/56、命令表一致、
  英文残留 4 条（上限 5）、设置项一致性 0 问题。
- `node tools/theme-consistency-check.js`：全部通过（含新增的令牌齐全 / 防回潮检查）。
- `node tools/check-cmd-map.js`、`node tools/test-ui.js`、`node tools/test-pages.js`、
  E2E 场景语法与清单均通过。

## 升级方式

覆盖 `QuickAchieve.exe` 即可，配置与数据目录不变（`%APPDATA%\QuickAchieve`）。
