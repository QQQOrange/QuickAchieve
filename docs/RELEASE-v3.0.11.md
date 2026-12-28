# Quick Achieve v3.0.11

> 修复**横条右键回归**：横条显示后右键点击横条不再展开「更多引擎」页。
> 根因不在前端 `qs://rclick` 判定，而在 Rust 侧的右键检测：钩子主路在本机
> 从未收到过 `WM_RBUTTONDOWN`（`rdown on bar` 日志历史上 0 条），唯一真正
> 生效的是 70ms 一次的轮询兜底——它会把一次快速右键整段漏在两次采样之间。
> 本版把轮询收紧到 10ms，并在页面里补了一条不经过任何全局钩子的
> `mousedown`（按下沿）兜底；原有右键语义与其它交互全部保持不变。
> 配置格式未变，覆盖 exe 即可升级。

**SHA256: 74777C393409091BEBE7F3E310745264EA13E6F4323BBBC108691156E59F6308**

## 一、问题现象与根因

### 用户看到的

- 横条已经显示在屏幕上，**右键点横条没有任何反应**：既不展开「更多引擎」页，
  也不弹换图标菜单（WebView2 原生右键菜单本来就被压掉了，所以就是"什么都没发生"）；
- 左键点横条按钮（搜索 / 收藏）、悬停提示、划词弹出、点外面收起都正常。

### 根因（真实日志证据）

检查 `%APPDATA%\QuickAchieve\log.txt` 与 `log.1.txt`（截至 v3.0.10 会话）：

| 日志行 | 含义 | 历史条数 |
| --- | --- | --- |
| `rdown on bar -> css …` | 钩子主路（`WH_MOUSE_LL` → `Ev::RDown` → `qs://rclick`）命中横条 | **0** |
| `rbtn poll -> css …` | 轮询兜底（`spawn_bar_away_guard` 里每拍查右键）命中横条 | 3（全部成功右键） |
| `[js] rclick-hook at …` | 前端收到 `qs://rclick` 并处理 | 3（与上面一一对应） |

- 钩子主路在这台机器上**从来没生效过**：`WM_RBUTTONDOWN` 在到达我们的
  `mouse_proc` 之前就被别的全局鼠标钩子吃掉了（所以连"右键横条外面收起"的
  `dismiss_bar` 日志也只在左键路径出现）。
- 唯一真正可用的路径是 `spawn_bar_away_guard` 里 `TICK_SHOWN_MS = 70ms` 的
  轮询兜底。人手一次快速右键的按下沿常常只有 40~70ms——整段落在两次 70ms
  采样之间时，`rdown && !last_rbtn` 永远采不到，轮询静默漏过，于是既没有
  `rbtn poll` 也没有 `qs://rclick`，前端自然毫无反应。
- v3.0.10 最新会话（`12:36:41` 横条显示期间）里 `rdown on bar` / `rbtn poll` /
  `rclick-hook` 均为 0 条，而同时间段左键 `open_search`、悬停 `tip`、事件
  `qs://show` 全部正常——进一步排除了前端、IPC 与窗口几何的问题。

## 二、修复

### 1. Rust：轮询兜底收紧到 10ms，并补齐"横条外右键收起"

`src/main.rs` `spawn_bar_away_guard`：

- `TICK_SHOWN_MS` 由 `70` 改为 `10`（只在横条可见期间跑，每拍仅
  `GetCursorPos` + `GetAsyncKeyState` 两个微秒级查询）；任何 ≥16ms 的按压
  必被采到，不再受采样相位影响。
- 轮询命中右键按下沿后按落点分两种，与 `Ev::RDown` 臂语义一致：
  - 落在横条实体（`is_bar_inner`：胶囊 / 面板 / 菜单 / 包裹菜单）→ 换算窗口内
    CSS 坐标发 `qs://rclick`；
  - 落在横条外 → `dismiss_bar()`（收藏面板钉住时忽略并记日志），
    补上钩子主路被吞时"右键点外面不收"的缺口。

### 2. 前端：新增不依赖全局钩子的页面内右键兜底

`ui/bar.js`：

- 把原 `listen('qs://rclick')` 里的判定抽成 `handleBarRclick(x, y, src)`，钩子 /
  轮询 / 页面内三条来源共用同一套逻辑与同一个 `lastMenuAt` 去重窗（150ms），
  正常环境两边都到也不会重复开菜单。
- 新增页面内监听（`document` 捕获阶段）：
  - `mousedown`（`button === 2`，**按下沿**）→ 落在可见实体包围盒内就调
    `handleBarRclick(..., 'dom')`；
  - `contextmenu` → 只压原生菜单；仅当 800ms 内没有对应的 `mousedown`（触屏长按
    等只有 contextmenu 的设备）才兜底触发，避免"抬起时窗口已挪位"再判一次
    （历史「按住有菜单、一松开就没了」的根因）。
- 新增 `inBarHitBox(x, y)`：与 `pushLayout` 上报给 Rust `is_bar_inner` 同一套
  包围盒（未被 ghost 的 `#bar` / 展开的 `#panel` / `#menu` / 包裹菜单），
  透明留白里的右键不算"点在横条上"。
- 窗口收起时在屏外不可点，天然满足"仅横条已显示时触发"。

### 3. 回归护栏

- `src/main.rs` 新增 `v3011_rclick_guard` 两条静态断言：
  `右键轮询采样间隔必须足够密`（`TICK_SHOWN_MS <= 20`）、
  `右键轮询必须覆盖横条内外两种落点`（`qs://rclick` 发射 + 外部 `dismiss` 分支存在）。
- `tools/test-ui.js` 新增 6 条 jsdom 用例：包围盒内 `mousedown` 右键 → 更多引擎页
  展开且非收藏模式；包围盒外（留白）不触发；紧随的 `contextmenu` 不再二次触发；
  只有 `contextmenu` 时仍能兜底展开。

## 三、交互语义（保持不变）

- 面板**没开**：右键横条任意处（含引擎图标）→ 展开「更多引擎」页（不是 toggle）。
- 面板**已开**：右键引擎图标 → 换图标 / 固定或移除菜单；右键 ★ → 换图标 /
  恢复默认；面板空白或内部 → 保持不动；横条空白 → 保持不动。
- 左键点引擎格子仍走 `open_search`；左键点外面收起、`qs://show` / `qs://hidden`
  状态复位、钉住收藏面板忽略点外面等逻辑均未改。

## 四、测试与验证

- `cargo test -- --test-threads=1`：593 passed / 0 failed / 3 ignored（含新增 v3011_rclick_guard 两条护栏）
- `node tools/test-ui.js`：890 / 890 通过（含新增 6 条右键用例）。
- `node tools/test-pages.js`：56 / 56 通过；`node tools/check-cmd-map.js`：一致。
- `node tools/check-all.js`：前端五项自检全部通过。
- `node tools/theme-consistency-check.js`：全部通过。
- E2E 场景语法与 `node tools/e2e/run.js --list`（4 个场景）：通过。

## 五、升级方式

覆盖 `QuickAchieve.exe` 即可，配置与数据目录不变（`%APPDATA%\QuickAchieve`）。
