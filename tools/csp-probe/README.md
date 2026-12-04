# CSP 运行时验证（v3.0.3）

`src/t.rs` 这次给**每一个**内嵌响应加了 `Content-Security-Policy`。静态推断能排除
大部分坑，但有三条**只能实测**：

1. `script-src` 里的 sha256 hash 是否真的被浏览器接受（口径差一点就全页静默失效）；
2. `AddScriptToExecuteOnDocumentCreated`（`bridge.js` → `window.__TAURI__`）是否被 CSP 拦；
3. `ExecuteScript`（`reply()` 回包）是否被 CSP 拦 —— 若是，整个 IPC 桥当场断掉。

## 怎么跑

```bash
# 终端 1：起本地服务器（真实 ui/ + 真实 CSP 头，hash 用与 src/t.rs 同算法现算）
python serve.py "../../ui" 9455

# 终端 2：Edge headless + CDP 跑断言
node verify-edge.js 9460 9455
```

退出码 0 = 全绿。结果写在 `verify-edge.txt`。

## 结论（2026-12-04 实测，8 项全绿）

| 断言 | 结果 |
|---|---|
| 注入脚本未被拦（`bridge.js` / `__TAURI__` 可用） | ✓ |
| `ExecuteScript` 未被拦（`reply()` 回包可达） | ✓ |
| 授权的内联脚本已执行（hash 命中） | ✓ |
| 未授权的内联脚本被拦 | ✓ |
| `on*` 内联事件被拦 | ✓ |
| 外链脚本放行（`'self'`） | ✓ |
| 真实页 `lock.html` 内联脚本已执行 | ✓ |
| 真实页 `lock.html` 的 bridge 可用 | ✓ |

两处 violation 日志是**预期的**（探针页里故意放的未授权脚本 + `onclick`），
证明 CSP 确实在拦该拦的东西。

## 为什么用 Edge 而不是 WebView2 本身

Edge 与 WebView2 是**同一个 Chromium 内核、同一套 CDP 注入机制**，所以
`Page.addScriptToEvaluateOnNewDocument` ≡ `AddScriptToExecuteOnDocumentCreated`、
`Runtime.evaluate` ≡ `ExecuteScript`，结论等价。

用它而不是起 QuickAchieve 第二个实例的原因：主程序启动会装**进程级**的
`WH_KEYBOARD_LL` / `WH_MOUSE_LL` 低级钩子，第二个实例会与用户正在用的实例
同时收到每一次按键和鼠标事件 —— 会干扰正常使用。

> 曾经试过直接用 wry/tao 起一个 WebView2 探针，**没跑通**：tao 的 `ControlFlow`
> 在没有事件时不再调回调，而在首帧就 `build()` WebView 会让
> `CreateCoreWebView2Controller` 永久等一个还没就绪的父窗口。代码已删，
> **请用上面的 Edge 方案**。
