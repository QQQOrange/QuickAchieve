# tools/archive —— 一次性探针与取证脚本（v3.0.3 归档）

这里放的是**已经完成历史使命**的脚本：某一次修 bug / 量性能 / 取证时写的，
结论已经落进 `src/` 与 `ui/` 的注释里，之后再没跑过。归档的目的是让
`tools/` 本身恢复成"能一眼看出哪些是活的工具"的样子 —— 归档前 `tools/` 里有
175 个 `.js`，其中 30 来个是 CI / 发版链真正会跑的。

## 不要在这里找活工具

活工具都在 `tools/` 根目录：

| 类别 | 脚本 |
| --- | --- |
| CI / 发版门槛 | `check-all.js` `test-ui.js` `test-pages.js` `check-cmd-map.js` `check-settings.js` `i18n-coverage.js` `i18n-audit.js` `test-i18n.js` `test-shared.js` `release.ps1` `deploy.ps1` |
| 数据管线 | `add-engines.py` `extract-engines.js` `fetch-icons.js` `verify-engines.js` `gen-i18n.js` `gen-icon.js` `find-missing-i18n.js` |
| 常驻分析 | `theme-consistency-check.js` `scan-invoke-catch.js` `perf-baseline.ps1` |
| 端到端 | `tools/e2e/`（CI 会跑 `run.js --list`） |
| v3.0.3 新增的实测 | `tools/csp-probe/`（CSP 端到端验证） `h3-mem-probe.js`（设置页内存分段） `_ws-tree.ps1`（进程树内存求和） |

## 归档时改过什么

只改了**一处**：仓库根的解析多了一层 `..`（因为脚本下沉了一级）。
具体是这几种写法：

```js
path.join(__dirname, '..')                          → path.join(__dirname, '..', '..')
os.path.dirname(os.path.abspath(__file__))          → os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
                                                    → 再套一层 os.path.dirname
path.join(__dirname, '_ws-tree.ps1')                → path.join(__dirname, '..', '_ws-tree.ps1')
```

除此之外**一个字节都没动** —— 逻辑、参数、输出文件名全部原样。

## 想重跑某一个

这些脚本大多需要**真实桌面会话**（真窗口、真热键、真鼠标事件、CDP 连真实
WebView2）。在无桌面的会话里跑不起来（WebView2 建不出窗口）。要重跑就把它
`git mv` 回 `tools/` 根目录 —— 路径那层 `..` 记得改回去。

## 为什么留着不删

`src/` 与 `ui/` 里有几十处注释把这里的脚本当**证据**引用，例如：

- `src/paths.rs` —— `tools/archive/r55-paths-crosscheck.js` 逐条比对 50 个边界样本
- `src/matting.rs` —— `tools/archive/r79-matting-visual.js` / `r79-real-icons.js` / `r79-zoom.js` 抓到的白边
- `src/aimatte.rs` / `src/iconedit.rs` —— `tools/archive/r80-ai-probe.js` / `r80-ai-visual.js` 试出的稳妥值
- `src/main.rs` —— `tools/archive/r50-drag-probe.js` / `select-bar-probe.js` / `r56-tmppic-probe.js`
- `ui/settings.js` —— `tools/archive/r75-mem-states.js` 的历史内存数据（已被 v3.0.3 的实测推翻，见那段注释）

删掉它们，那些"为什么是这个数 / 为什么这么判"的注释就变成没有出处的断言，
下一个人只能重新量一遍。
