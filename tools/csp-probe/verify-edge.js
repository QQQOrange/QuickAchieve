/* ============================================================================
 *  CSP 运行时断言 —— 用 Edge（与 WebView2 同一 Chromium 内核）做等价验证
 *
 *  验四条（每一条都是 src/t.rs 这次新加 CSP 的真实风险点）：
 *    A. AddScriptToExecuteOnDocumentCreated ≡ CDP `Page.addScriptToEvaluateOnNewDocument`
 *       注入的脚本是否被 CSP 拦 —— 这就是 `bridge.js` / `window.__TAURI__`；
 *    B. ExecuteScript ≡ CDP `Runtime.evaluate` 是否被拦 —— 这就是 `reply()` 回包；
 *    C. `script-src` 的 sha256 hash 是否真的放行**授权的**内联 <script>；
 *    D. 未授权的内联脚本 / on* 内联事件 / 外链脚本是否被正确处置
 *       （外链应当放行——'self'；未授权内联与 on* 应当被拦）。
 *
 *  用法：node verify-edge.js <CDP端口> [http端口]
 * ========================================================================== */
const CDP_PORT = Number(process.argv[2] || 9460);
const HTTP_PORT = Number(process.argv[3] || 9455);

const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const L = [];
const rec = (s) => { L.push(s); console.log(s); };

const EDGE = [
    'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
].find((p) => fs.existsSync(p));
if (!EDGE) { rec('✗ 找不到 msedge.exe'); process.exit(2); }

const UDIR = path.join(require('os').tmpdir(), 'qs-csp-edge-' + CDP_PORT);

async function cdp(ws, method, params) {
    const id = Math.floor(Math.random() * 1e9);
    return new Promise((resolve, reject) => {
        const to = setTimeout(() => reject(new Error(method + ' 超时')), 15000);
        const onMsg = (ev) => {
            let m;
            try { m = JSON.parse(ev.data); } catch (e) { return; }
            if (m.id !== id) return;
            clearTimeout(to);
            ws.removeEventListener('message', onMsg);
            if (m.error) reject(new Error(method + ': ' + JSON.stringify(m.error)));
            else resolve(m.result);
        };
        ws.addEventListener('message', onMsg);
        ws.send(JSON.stringify({ id, method, params: params || {} }));
    });
}
async function evalJs(ws, expr) {
    const r = await cdp(ws, 'Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) {
        throw new Error('JS 异常: ' + JSON.stringify(r.exceptionDetails.exception || r.exceptionDetails.text));
    }
    return r.result.value;
}

const VIOLATIONS = [];
const CONSOLE = [];

(async () => {
    const edge = spawn(EDGE, [
        '--headless=new',
        '--remote-debugging-port=' + CDP_PORT,
        '--user-data-dir=' + UDIR,
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-gpu',
        'about:blank',
    ], { stdio: 'ignore', detached: false });

    let t = null;
    const t0 = Date.now();
    while (Date.now() - t0 < 25000) {
        try {
            const r = await fetch('http://127.0.0.1:' + CDP_PORT + '/json/list');
            const ts = await r.json();
            t = ts.find((x) => x.type === 'page');
            if (t) break;
        } catch (e) { /* 还没起来 */ }
        await sleep(300);
    }
    if (!t) { rec('✗ Edge 的 CDP 没起来'); try { edge.kill(); } catch (e) {} process.exit(2); }
    rec('Edge CDP 就绪: ' + (t.url || 'about:blank'));

    const ws = new WebSocket(t.webSocketDebuggerUrl);
    await new Promise((res, rej) => {
        ws.addEventListener('open', res, { once: true });
        ws.addEventListener('error', () => rej(new Error('ws 连不上')), { once: true });
    });

    ws.addEventListener('message', (ev) => {
        let m;
        try { m = JSON.parse(ev.data); } catch (e) { return; }
        if (m.method === 'Log.entryAdded') {
            const e = m.params.entry;
            CONSOLE.push(`[${e.level}] ${e.text}`);
            if (/Content Security Policy/i.test(e.text)) VIOLATIONS.push(e.text);
        } else if (m.method === 'Runtime.consoleAPICalled') {
            CONSOLE.push(`[console.${m.params.type}] ` + m.params.args.map((a) => a.value ?? a.description ?? '').join(' '));
        } else if (m.method === 'Runtime.exceptionThrown') {
            const d = m.params.exceptionDetails;
            CONSOLE.push(`[exception] ${d.text} ${(d.exception && d.exception.description) || ''}`);
        }
    });
    await cdp(ws, 'Log.enable');
    await cdp(ws, 'Runtime.enable');
    await cdp(ws, 'Page.enable');

    // ---- A. 注入脚本（≡ AddScriptToExecuteOnDocumentCreated / bridge.js）----
    await cdp(ws, 'Page.addScriptToEvaluateOnNewDocument', {
        source: 'window.__TAURI__ = { core: { invoke: function(c,a){ return Promise.resolve({cmd:c,args:a}); } } }; window.__BRIDGE_OK__ = true;',
    });

    await cdp(ws, 'Page.navigate', { url: `http://127.0.0.1:${HTTP_PORT}/__probe.html` });
    await sleep(2500);
    rec('页面 url: ' + (await evalJs(ws, 'location.href')));

    const a = await evalJs(ws, 'JSON.stringify({tauri: typeof window.__TAURI__, core: !!(window.__TAURI__&&window.__TAURI__.core), invoke: typeof (window.__TAURI__&&window.__TAURI__.core&&window.__TAURI__.core.invoke), bridgeOk: !!window.__BRIDGE_OK__})');
    rec('A. 注入脚本（≡ bridge.js）: ' + a);

    // ---- C/D. 内联脚本 hash / 未授权内联 / on* / 外链 ----
    const c = await evalJs(ws, 'JSON.stringify({inlineOk: !!window.__INLINE_OK__, inlineTag: window.__INLINE_TAG__||null, inlineEvil: !!window.__INLINE_EVIL__, extOk: !!window.__EXT_OK__, onClickAttr: !!document.getElementById("lnk")})');
    rec('C/D. 脚本放行情况: ' + c);

    // on* 事件：点击后看有没有执行（应当**没**执行 —— hash 不覆盖事件处理器）
    await evalJs(ws, 'document.getElementById("lnk").click()');
    await sleep(300);
    const d = await evalJs(ws, 'JSON.stringify({onClickRan: !!window.__ONCLICK__})');
    rec('D. on* 内联事件: ' + d);

    // ---- B. Runtime.evaluate（≡ ExecuteScript / reply() 回包）----
    // 注意：这一步本身**就是**用 Runtime.evaluate 完成的 —— 它能返回结果，
    // 本身就证明 ExecuteScript 不受 CSP 约束。再显式测一次写入全局。
    let b = null;
    try {
        b = await evalJs(ws, 'window.__REPLY_OK__ = true; JSON.stringify({replyOk: !!window.__REPLY_OK__})');
    } catch (e) {
        b = 'ERR: ' + e.message;
    }
    rec('B. ExecuteScript（≡ reply 回包）: ' + b);

    // ---- 真实页面：lock.html（13 个页面里内联脚本最关键的一个）----
    await cdp(ws, 'Page.navigate', { url: `http://127.0.0.1:${HTTP_PORT}/lock.html` });
    await sleep(2500);
    const real = await evalJs(ws, `(function(){
      let sayFn=false, invokeConst=false;
      try { sayFn = typeof say === 'function'; } catch(e){}
      try { invokeConst = typeof invoke === 'function'; } catch(e){}
      return JSON.stringify({
        url: location.href,
        hasPwd: !!document.getElementById('pwd'),
        hasBtn: !!document.getElementById('btnGo'),
        inlineSayFn: sayFn,
        inlineInvokeConst: invokeConst,
        tauri: typeof window.__TAURI__,
        sharedJs: typeof window.QS_I18N,
      });
    })()`);
    rec('真实页 lock.html: ' + real);

    rec('');
    rec('—— CSP violation ——');
    if (!VIOLATIONS.length) rec('  （无）');
    VIOLATIONS.forEach((v) => rec('  · ' + v));

    rec('');
    rec('—— console ——');
    CONSOLE.slice(0, 30).forEach((x) => rec('  ' + x));

    // ---- 判定 ----
    const A = JSON.parse(a), C = JSON.parse(c), D = JSON.parse(d), R = JSON.parse(real);
    const checks = {
        'A 注入脚本未被 CSP 拦（bridge.js / __TAURI__ 可用）': A.tauri === 'object' && A.core && A.invoke === 'function',
        'B ExecuteScript 未被拦（reply 回包可达）': (() => { try { return JSON.parse(b).replyOk === true; } catch (e) { return false; } })(),
        'C 授权的内联脚本已执行（hash 命中）': C.inlineOk === true,
        'D 未授权内联脚本被拦': C.inlineEvil === false,
        'D on* 内联事件被拦': D.onClickRan === false,
        '外链脚本放行（self）': C.extOk === true,
        '真实页 lock.html 内联脚本已执行': R.inlineSayFn || R.inlineInvokeConst,
        '真实页 lock.html 的 bridge 可用': R.tauri === 'object',
    };
    rec('');
    rec('—— 判定 ——');
    let all = true;
    for (const [k, v] of Object.entries(checks)) {
        rec(`  ${v ? '✓' : '✗'} ${k}`);
        if (!v) all = false;
    }
    rec('');
    rec(all ? '结论：PASS —— CSP 既放行该放行的，也拦住了该拦的' : '结论：FAIL —— 见 ✗ 项');

    fs.writeFileSync(path.join(__dirname, 'verify-edge.txt'), L.join('\n'), 'utf8');
    try { ws.close(); } catch (e) {}
    try { edge.kill(); } catch (e) {}
    process.exit(all ? 0 : 1);
})().catch((e) => {
    rec('✗ 脚本异常: ' + (e && e.stack || e));
    fs.writeFileSync(path.join(__dirname, 'verify-edge.txt'), L.join('\n'), 'utf8');
    process.exit(3);
});
