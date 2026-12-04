/* ============================================================================
 * 门禁：bridge.js 的默认路径**不得**挂超时定时器（v3.0.6 / B2）
 * ----------------------------------------------------------------------------
 * # 为什么要有这条门禁
 *
 * v3.0.5 给**每一条** `invoke()` 都挂了 30 秒硬超时，理由是"后端卡住时 Promise
 * 永远 pending、界面一直转圈"。但那条注释同时写着"慢命令由调用方用
 * `opts.timeoutMs` 传更长的上限" —— 而 `grep -rn timeoutMs ui/` **只命中
 * bridge.js 自身**，没有任何一个调用点真的传了第三个参数。
 *
 * 于是 30s 实打实地套在了**每一条**命令上，而下面这些命令的后端超时全都 > 30s：
 *   · `update_install`（下载，分钟级）—— 前端第 30 秒 reject 报错，
 *     **后端继续跑完并装好了**，用户看到"失败"而软件其实已更新；
 *   · `trans_run` / `trans_test`（t.rs 注释明写"网络，25~90 秒"）；
 *   · `ocr_rerun` / `ocr_rescan`（main.rs deadline = now + 90s）；
 *   · `icon_remove_bg`（ONNX 推理）；
 *   · `shortcut_pick_icon` / `pick_icon`（icon_cmds.rs `recv_timeout(300s)`）；
 *   · `export_items` / `export_config`（300s）、`fav_add_image`（120s）、
 *     `img_tools` 三处（180s）；
 *   · `ai_matting` 模型下载（aimodels.rs **1800s = 30 分钟**）；
 *   · `webdav_*` 五个、`restore_backup_file`、`update_check`、`local_answer`。
 *
 * 文件对话框类**更确定会坏**：同步命令在主线程 `drain_ipc` 上阻塞，`reply()`
 * 走 `eval_in` 投回主线程 —— 主线程被对话框占着，回复送不回来，用户选完文件
 * 看到的是 30 秒前就弹出的超时错误。
 *
 * **这是本轮自己引入的真实功能回归**（改之前没有超时，慢命令是好的）。
 *
 * # 这条门禁守什么
 *
 * 断言 bridge.js 里 `invoke()` 的默认路径**不挂** `setTimeout`：
 *   ① 不能出现 `|| 30000` 这类"缺省即超时"的写法；
 *   ② `timeoutMs` 必须来自 `opts`（调用方显式传），不能有硬编码兜底值；
 *   ③ `setTimeout` 必须被 `if (timeoutMs)` 包住（opt-in）。
 *
 * # 用法
 *
 *   node tools/check-bridge-timeout.js
 *
 * 退出码 0 = 通过；1 = 违规。
 * ========================================================================== */
'use strict';
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const FILE = path.join(ROOT, 'src', 'bridge.js');

const fails = [];
const src = fs.readFileSync(FILE, 'utf8');

/* ⚠⚠ v3.0.7（N3 补充）：**必须有同步兜底退出**，且声明必须在行为验证 IIFE
 * **之前**（它是 `let`，晚声明会让 IIFE 里的赋值踩 TDZ 直接 ReferenceError）。
 *
 * 行为验证改成异步之后，最终判定挪进了 `.then` 回调。问题：如果脚本在
 * 回调跑完之前就**自然结束**（例如 bridge.js 语法错误导致 `vm.runInContext`
 * 抛错，或者进程事件循环提前清空），那个 `process.exit` **永远不会执行** ——
 * Node 以退出码 0 结束，门禁报"通过"。
 *
 * 我实测过这个漏洞：把 bridge.js 注入成语法错误，门禁输出两行 [OK] 然后
 * **EXIT=0 全绿**。这比 N3 本身更危险：语法错误 = 垫层根本加载不了 = 前端全崩，
 * 而门禁说"全部通过"。
 *
 * 两个兜底：
 *   ① `exitCode` 显式设成 1（默认就是失败），只有行为验证走完全程才 exit(0)；
 *   ② `exit` 钩子：进程要退出时若判定还没跑完，补打 FAIL 并把退出码改成 1。 */
process.exitCode = 1;
let 判定完成 = false;
process.on('exit', function (code) {
    if (!判定完成) {
        console.error('=== bridge.js 超时门禁失败 ===');
        console.error('  [FAIL] 行为验证没跑完进程就退出了（原退出码 ' + code + '）—— ' +
            '异步判定未执行。常见原因：bridge.js 语法错误导致沙箱加载失败。' +
            '门禁不能在这种状态下报通过。');
        process.exitCode = 1;
    }
});

/* 只看 `invoke()` 函数体：超时逻辑全在那里。 */
const start = src.indexOf('function invoke(');
if (start < 0) {
    console.error('[FAIL] bridge.js 里找不到 function invoke(');
    process.exit(1);
}
const body = src.slice(start);

/* ① 禁止"缺省即 30 秒"：`(opts && opts.timeoutMs) || 30000` 这类写法
 *    一旦回来就是 B2 复发。 */
const defaultTimeout = body.match(/\|\|\s*\d{3,}/g);
if (defaultTimeout) {
    fails.push(
        'invoke() 里出现了「缺省即超时」的兜底值：' +
        defaultTimeout.join(', ') +
        ' —— 默认路径必须**不挂**定时器（B2）'
    );
}

/* ② timeoutMs 只能来自 opts，不能有硬编码常量兜底。 */
const decl = body.match(/var\s+timeoutMs\s*=\s*([^\n;]+);/);
if (!decl) {
    fails.push('invoke() 里找不到 `var timeoutMs = ...` 声明');
} else {
    const expr = decl[1].trim();
    if (!expr.includes('opts')) {
        fails.push(
            '`timeoutMs` 的来源不是 opts（实际：' + expr +
            '）—— 超时必须是调用方显式传入的 opt-in'
        );
    }
    if (/\d{3,}/.test(expr)) {
        fails.push(
            '`timeoutMs` 的声明里带了硬编码毫秒数（' + expr +
            '）—— 默认必须无超时'
        );
    }
}

/* ③ setTimeout 必须被 `if (timeoutMs)` 包住（opt-in）。 */
const timerIdx = body.indexOf('setTimeout(');
if (timerIdx < 0) {
    /* 完全没有 setTimeout 也算通过（更彻底的 opt-in），但要提示。 */
    console.log('[OK]   invoke() 里没有 setTimeout —— 默认路径不挂定时器');
} else {
    const before = body.slice(0, timerIdx);
    if (!/if\s*\(\s*timeoutMs\s*\)/.test(before)) {
        fails.push(
            'invoke() 里的 setTimeout 没有被 `if (timeoutMs)` 包住 —— ' +
            '默认路径会挂上定时器（B2 复发）'
        );
    } else {
        console.log('[OK]   setTimeout 被 `if (timeoutMs)` 包住（opt-in）');
    }
}

/* ④ timer 初值必须是 null 而不是直接 setTimeout(...)：否则没传 opts 时
 *    `pending` 里存的 timer 会是 undefined（无害）但语义不清，且
 *    `clearTimeout(timer)` 处的判空会失效。 */
if (/var\s+timer\s*=\s*setTimeout\(/.test(body)) {
    fails.push('`var timer = setTimeout(...)` —— 应先 `var timer = null` 再按需挂');
}

/* ⑤ v3.0.7（L10）：`timeoutMs` 的**所有**赋值点都必须来自 opts。
 *
 *    ⚠ v3.0.6 的断言 ② 只抓**单行声明** `/var\s+timeoutMs\s*=\s*([^\n;]+);/`，
 *    于是下面这种**两行写法**两条正则都漏：
 *
 *      var timeoutMs = opts && opts.timeoutMs;
 *      if (!timeoutMs) timeoutMs = 30000;   // ← 绕过：默认路径又挂上了 30s
 *
 *    断言 ① 也漏（它只找 `|| <数字>`，这里是 `if (!x) x = <数字>`）。
 *
 *    这里扫**全部**赋值点（普通 `=` 与 `||=` / `??=` / `&&=` / `+=` 复合赋值），
 *    任何一处 RHS 出现 3 位以上裸数字、或来源不含 `opts`，都判违规。
 *
 *    ⚠ 正则要求 `timeoutMs` 前面是行首 / `;` / `{` / `}` / 空白，
 *    所以 `opts.timeoutMs`（前面是 `.`）不会被误当成赋值点。 */
const assignRe =
    /(?:^|[;{}\s])(?:var\s+|let\s+|const\s+)?timeoutMs\s*(\|\|=|&&=|\?\?=|\+=|=)\s*([^;\n]*)/g;
let 赋值点数 = 0;
const 赋值点fails = [];
for (const m of body.matchAll(assignRe)) {
    赋值点数 += 1;
    const op = m[1];
    const rhs = (m[2] || '').trim();
    if (!rhs.includes('opts')) {
        赋值点fails.push(
            '`timeoutMs ' + op + ' ' + rhs +
            '` —— 第 ' + 赋值点数 + ' 个赋值点的来源不是 opts。' +
            '默认路径必须**不挂**定时器（B2），超时只能由调用方显式传入'
        );
    }
    if (/\d{3,}/.test(rhs)) {
        赋值点fails.push(
            '`timeoutMs ' + op + ' ' + rhs +
            '` —— 第 ' + 赋值点数 + ' 个赋值点带了硬编码毫秒数。' +
            '这正是 v3.0.5 那个「每条命令都套 30s」的功能回归（B2）'
        );
    }
    /* ⚠⚠ v3.0.7（L10，第二次修）：**RHS 不得含 `||` / `??` 兜底**。
     *
     * v3.0.7 第一版只加了上面两条（来源必须含 opts、不得带 3 位以上裸数字），
     * QA 实测**照样能绕过**：
     *
     *     var DEFAULT_TIMEOUT = 30000;                              // 数字在别处
     *     var timeoutMs = (opts && opts.timeoutMs) || DEFAULT_TIMEOUT;
     *     //                        ↑ 含 opts ✓    ↑ 无 3 位数字 ✓
     *
     * —— 门禁 EXIT=0 全绿，而 B2 回归**完全复活**（默认路径又挂上了 30s）。
     * `DEFAULT_TIMEOUT` 这个常量名不含数字，正则 `\d{3,}` 抓不到；来源检查只看
     * 有没有 `opts`，也过。
     *
     * 根因：断言只检查了"来源"和"字面量"，没检查**是否存在兜底分支**。而 B2 的
     * 本质恰恰是"默认路径被兜底成了超时"。所以只要 RHS 出现 `||` / `??`（= 存在
     * "opts 没给就退到别的值"这条分支），无论兜底值写成什么，都判违规。 */
    if (/\|\||\?\?/.test(rhs)) {
        赋值点fails.push(
            '`timeoutMs ' + op + ' ' + rhs +
            '` —— 第 ' + 赋值点数 + ' 个赋值点带 `||` / `??` 兜底分支。' +
            'B2 的本质就是「默认路径被兜底成超时」，常量兜底（`|| DEFAULT_TIMEOUT`）' +
            '能让门禁全绿而回归完全复活。超时必须**只**来自调用方显式传入的 opts'
        );
    }
}
if (赋值点数 === 0) {
    fails.push('invoke() 里一个 `timeoutMs` 赋值点都没扫到 —— 正则失效了，这条门禁已经形同虚设');
} else if (赋值点fails.length) {
    /* ⚠ 有违规时**不能**再打 [OK] —— v3.0.7 第一次写这个门禁时就是无论成败都打
     * 一句「N 个赋值点全部来自 opts」，跟下面两条 [FAIL] 自相矛盾，会误导人。 */
    for (const f of 赋值点fails) fails.push(f);
} else {
    console.log('[OK]   timeoutMs 的 ' + 赋值点数 + ' 个赋值点全部来自 opts（无硬编码兜底）');
}

/* ============================================================================
 * ⑥ v3.0.7（N2）：**行为验证** —— 上面 ①~⑤ 全是语法模式匹配，堵不住语义绕过。
 *
 * QA 实测出两种**语法上完全合规、语义上 B2 完全复活**的写法：
 *
 *   变体 A（三元兜底，无 `||` 无 `??`，来源含 opts，无 3 位数字）：
 *       var DEFAULT_TIMEOUT = 30000;                       // 在 invoke() 外
 *       var timeoutMs = opts && opts.timeoutMs ? opts.timeoutMs : DEFAULT_TIMEOUT;
 *
 *   变体 B（函数兜底）：
 *       function pickTimeout(o){ return (o && o.timeoutMs) || 30000; }  // 在 invoke() 外
 *       var timeoutMs = pickTimeout(opts);
 *
 * 两种都让门禁 EXIT=0 全绿，而默认路径**又挂上了 30s**。
 *
 * # 根因
 *
 * 门禁做的是**语法**检查（查 `||` / `??` / 数字 / 来源），而 B2 的本质是**语义**
 * 问题："默认路径到底有没有挂定时器"。任何把兜底藏进三元表达式、函数调用、
 * 外部常量、IIFE、对象默认值的写法都能过 —— 正则永远追不完。
 *
 * # 改法：直接跑一遍
 *
 * 在沙箱里 stub 掉 `window.__TAURI__`，**实际调用** `invoke('x')`（不带 opts），
 * 并给 `setTimeout` 装计数器。断言：
 *   · 不传 opts → **一个定时器都不许创建**（这才是 B2 的真正判据）；
 *   · 显式传 `opts.timeoutMs` → **必须**创建恰好 1 个定时器（证明 opt-in 通道
 *     还活着，不是"把 setTimeout 整个删了"这种更糟的假修复）。
 *
 * 这条不依赖任何正则，所以**没有任何写法能绕过它**。
 * ========================================================================== */
(function 行为验证() {
    /* 沙箱：把 bridge.js 当 CommonJS 模块加载，`window` / `document` / `__TAURI__`
     * 全部 stub 掉。bridge.js 是 IIFE，挂到 `window.__qs_bridge` 之类；这里不关心
     * 它怎么导出 —— 我们只需要它的 `invoke` 真的被调用一次。 */
    const vm = require('vm');
    const timers = { created: 0, cleared: 0, delays: [] };

    const sandbox = {
        window: null,
        document: { addEventListener() {}, readyState: 'complete' },
        /* setTimeout 计数器：这是整个验证的核心 —— 数"默认路径建了几个定时器"。 */
        setTimeout: function (fn, ms) {
            timers.created += 1;
            timers.delays.push(ms);
            return timers.created;
        },
        clearTimeout: function (id) { timers.cleared += 1; },
        setInterval: function () { return 0; },
        clearInterval: function () {},
        /* ⚠ v3.0.7（N3）：沙箱也要提供 `setImmediate` / `queueMicrotask`。
         * 缺了它们，把兜底定时器藏进 `setImmediate` 的写法会因为 "not defined"
         * 而崩 —— 门禁虽然仍会 FAIL（崩了不能算通过），但**理由是错的**：
         * 报的是"代码崩了"而不是"默认路径挂了定时器"。真正该抓的违规被一句
         * 无关的 ReferenceError 掩盖了。补齐 stub 让行为验证的判据回到
         * "数定时器"本身。
         * （这两个是宿主 API 的透传，**不**计入 `timers.created` —— 我们只数
         * `setTimeout`。） */
        setImmediate: function (fn) { return setImmediate(fn); },
        clearImmediate: function (id) { clearImmediate(id); },
        queueMicrotask: function (fn) { return queueMicrotask(fn); },
        console: console,
        JSON: JSON,
        Promise: Promise,
        Error: Error,
        Object: Object,
        Array: Array,
        String: String,
        Number: Number,
        Boolean: Boolean,
        Math: Math,
        Date: Date,
        RegExp: RegExp,
        encodeURIComponent: encodeURIComponent,
        decodeURIComponent: decodeURIComponent,
    };
    sandbox.window = sandbox;
    sandbox.self = sandbox;
    sandbox.globalThis = sandbox;
    /* ⚠ v3.0.7（N3）：沙箱必须补齐 bridge.js 真正用到的宿主 API，否则 `invoke()`
     * 会因为 stub 缺件而 reject —— 而"崩了"会被新加的异常检查判成 FAIL
     * （这正是 N3 第二个口子要防的：崩了不能算通过）。
     * `window.ipc.postMessage` 是 bridge.js 的 IPC 出口（L48/137/170/242）。 */
    sandbox.ipc = { postMessage: function () { /* 沙箱里不需要真的发出去 */ } };
    sandbox.__TAURI__ = null;

    /* 找到 bridge.js 暴露 `invoke` 的方式：它把 API 挂到 `window.__TAURI__` 的
     * 垫层上，并可能同时挂 `window.__qs_*`。最稳的做法是：直接执行源码，然后从
     * 沙箱里找 `invoke`（`window.__TAURI__.core.invoke` 或全局 `invoke`）。 */
    let invokeFn = null;
    let execErr = null;
    try {
        const code = src + '\n;__qs_probe_invoke = (typeof invoke === "function") ? invoke : '
            + '(window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) '
            + '|| (window.__TAURI__ && window.__TAURI__.invoke) || null;';
        vm.createContext(sandbox);
        vm.runInContext(code, sandbox, { filename: 'bridge.js' });
        invokeFn = sandbox.__qs_probe_invoke;
    } catch (e) {
        execErr = e;
    }

    if (execErr || typeof invokeFn !== 'function') {
        fails.push(
            '行为验证跑不起来：' +
            (execErr ? String(execErr && execErr.message || execErr)
                     : '在沙箱里找不到 invoke（bridge.js 的导出方式变了？）') +
            '。这条门禁无法证明「默认路径不挂定时器」，请修沙箱适配或 bridge.js 结构。'
        );
        /* ⚠ v3.0.7（N3）：这里 `return` 之后进程会**自然退出**（没有 pending 的
         * 异步任务），异步的最终判定永远不会跑。所以必须在这里**同步**把 `fails`
         * 打出来并 exit —— 否则 `fails` 里这条记录没人打印，而退出码由 `exit`
         * 钩子兜成 1，输出却是空的，排查时看不到原因。 */
        判定完成 = true;
        console.error('=== bridge.js 超时门禁失败 ===');
        for (const f of fails) console.error('  [FAIL] ' + f);
        process.exit(1);
    }

    /* ⚠⚠ v3.0.7（N3）：**必须排空 microtask / 宏任务后再读计数**。
     *
     * 第一版沙箱在 `invoke()` **同步返回后立刻**读 `timers.created`。QA 抓到绕过：
     * 把兜底定时器推迟到 microtask 里创建，计数就是 0，门禁全绿而 B2 完全复活：
     *
     *     if (!timeoutMs) {
     *         Promise.resolve().then(function () {
     *             timer = setTimeout(function () { reject(...) }, 30000);
     *         });
     *     }
     *
     * —— 插在 `if (timeoutMs) {...}` **之后**，连断言 ③（"setTimeout 必须被 if
     * 包住"）也一并骗过。
     *
     * 所以这里同步返回后还要排空两层：
     *   · microtask（`Promise.then` / `queueMicrotask` / `await`）
     *   · 宏任务（`setTimeout(0)` / `setImmediate` —— 沙箱里 `setTimeout` 被我们
     *     劫持成计数器了，所以用 `setImmediate` + 一轮真实的微任务让位）
     * 排空后**仍然**必须为 0。
     *
     * ⚠ 排空用的 `setImmediate` / `Promise` 是**宿主**的（不是沙箱里被劫持的
     * `setTimeout`），所以不会污染 `timers.created` 计数。 */
    function 排空(fn) {
        /* 让出 3 轮 microtask + 2 轮宏任务：足够让 `Promise.then` 链、
         * `async` 函数体、`setImmediate` 回调全部跑完。 */
        return Promise.resolve()
            .then(function () { return Promise.resolve(); })
            .then(function () { return Promise.resolve(); })
            .then(function () {
                return new Promise(function (res) { setImmediate(res); });
            })
            .then(function () {
                return new Promise(function (res) { setImmediate(res); });
            })
            .then(fn);
    }

    /* ⚠⚠ v3.0.7（N3）：`invoke()` 同步抛错**不能静默吞掉**。
     *
     * 第一版是 `catch (e) { /* 不影响计数 *\/ }` —— QA 注入"默认路径在创建定时器
     * 之前抛错"，门禁 EXIT=0 全绿：定时器确实没建起来，但原因是**代码崩了**，
     * 不是"opt-in 正确"。把"崩了"当成"通过"是比漏报更糟的假绿。 */
    const 异常记录 = [];

    /* 场景 1：不传 opts —— 定时器必须为 0（B2 的真正判据）。 */
    timers.created = 0; timers.delays = [];
    try {
        const p1 = invokeFn('__qs_probe_no_such_cmd__');
        if (p1 && typeof p1.catch === 'function') {
            p1.catch(function (e) { 异常记录.push('invoke() 的 Promise reject: ' + String(e && e.message || e)); });
        }
    } catch (e) {
        异常记录.push('invoke() 同步抛错: ' + String(e && e.message || e));
    }

    return 排空(function () {
        if (异常记录.length) {
            fails.push(
                '**行为验证失败**：不传 opts 时 invoke() 抛异常 —— ' +
                异常记录.join(' | ') +
                '。定时器没建起来是因为**代码崩了**，不是「opt-in 正确」。' +
                '崩了不能算通过。'
            );
        }
        const 默认路径定时器数 = timers.created;
        if (默认路径定时器数 !== 0) {
            fails.push(
                '**行为验证失败**：不传 opts 调用 invoke()（排空 microtask / 宏任务后）' +
                '竟然创建了 ' + 默认路径定时器数 + ' 个定时器（delay = ' +
                JSON.stringify(timers.delays) + '）。这就是 B2 回归 —— 默认路径必须**不挂**定时器。' +
                '（无论兜底值藏在三元 / 函数 / 外部常量 / Promise.then / setImmediate 里，这条都能抓到）'
            );
        } else {
            console.log('[OK]   行为验证：不传 opts 时创建 0 个定时器（已排空 microtask / 宏任务）');
        }

        /* 场景 2：显式传 timeoutMs —— 必须创建恰好 1 个（证明 opt-in 通道还活着）。 */
        timers.created = 0; timers.delays = [];
        异常记录.length = 0;
        try {
            const p2 = invokeFn('__qs_probe_no_such_cmd__', null, { timeoutMs: 5000 });
            if (p2 && typeof p2.catch === 'function') {
                p2.catch(function (e) { 异常记录.push('invoke() 的 Promise reject: ' + String(e && e.message || e)); });
            }
        } catch (e) {
            异常记录.push('invoke() 同步抛错: ' + String(e && e.message || e));
        }

        return 排空(function () {
            if (异常记录.length) {
                fails.push(
                    '**行为验证失败**：显式传 `opts.timeoutMs` 时 invoke() 抛异常 —— ' +
                    异常记录.join(' | ')
                );
            }
            if (timers.created !== 1) {
                fails.push(
                    '**行为验证失败**：显式传 `opts.timeoutMs` 时（排空后）创建了 ' +
                    timers.created + ' 个定时器（应为恰好 1 个）。opt-in 通道坏了 —— ' +
                    '超时功能被整个删掉了，那是比 B2 更糟的假修复。'
                );
            } else {
                console.log('[OK]   行为验证：显式传 opts.timeoutMs 时创建恰好 1 个定时器（opt-in 通道正常）');
            }

            /* ⚠ 门禁主体必须等行为验证跑完（它现在是异步的）再判退出码。
             * 所以把"最终判定"挪到这里 —— `fails` 在此之后才完整。
             *
             * ⚠ `判定完成 = true` 必须在**任何** `process.exit` 之前设置：
             * `process.exit()` 会触发 `exit` 钩子，而钩子靠这个标志区分
             * "正常判完了"与"没跑完就退出"。漏设会让正常通过也被判成失败。 */
            判定完成 = true;
            if (fails.length) {
                console.error('=== bridge.js 超时门禁失败 ===');
                for (const f of fails) console.error('  [FAIL] ' + f);
                process.exit(1);
            }
            console.log('[OK]   默认路径不挂超时定时器（超时是 opt-in）');
            console.log('全部通过');
            process.exit(0);
        });
    });
})();
