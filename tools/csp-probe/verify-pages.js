/* ============================================================================
 *  真实页面 + 真实 CSP 的端到端验证（v3.0.3）
 *
 *  为什么需要它：`verify-edge.js` 验的是**合成探针页**（`__probe.html`）——
 *  它能证明"hash 机制对、注入不受约束、未授权脚本被拦"，但证明不了
 *  「真实的 13 个页面在真实 CSP 下一个功能都不少」。而本会话**跑不起主程序**
 *  （WebView2 在这个会话里建不出窗口，未改动的已部署版同样卡住），
 *  所以用 Edge（与 WebView2 同一 Chromium 内核）加载**真实的 ui/*.html**，
 *  配上 `serve.py` 现算的**真实 CSP 头**，把这条链补上。
 *
 *  验三件事：
 *    ① 13 个含内联 `<script>` 的页面：**0 条 CSP 违规**（14 个 hash 全部命中）；
 *    ② 注入的 `bridge.js`（≡ WebView2 的 AddScriptToExecuteOnDocumentCreated）
 *       与 `Runtime.evaluate`（≡ ExecuteScript）照常工作；
 *    ③ 设置页「全部引擎」能真的铺出来 —— 顺带量出列表的 DOM 节点数 / JS 堆，
 *       那是「虚拟滚动」唯一能省的东西（评估报告 H3 的收益上限）。
 *
 *  用法：node verify-pages.js [http端口] [CDP端口]
 * ========================================================================== */
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const ROOT = path.resolve(__dirname, '..', '..');
const UI = path.join(ROOT, 'ui');
const HTTP_PORT = Number(process.argv[2] || 9471);
const CDP_PORT = Number(process.argv[3] || 9472);

const L = [];
const rec = (s) => { L.push(s); console.log(s); };

const EDGE = [
    'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
].find((p) => fs.existsSync(p));
if (!EDGE) { rec('✗ 找不到 msedge.exe'); process.exit(2); }

const UDIR = path.join(os.tmpdir(), 'qs-pages-edge-' + CDP_PORT);

/* ── 真实 bridge.js + 一个只回答 get_config 的 ipc 桩 ─────────────────── */
const BRIDGE = fs.readFileSync(path.join(ROOT, 'src', 'bridge.js'), 'utf8')
    .replace('__QS_LABEL__', 'settings');

const STUB = `
(function () {
  var CONF = {
    version: '3.0.3', debug: false, theme: 'light', uiLang: 'zh',
    barList: ['百度', 'Google'], gridList: [], gridPages: [], gridAppPages: [],
    customEngines: [], apps: [], shortcuts: [], favorites: [],
    overrideIcons: {}, dirIcons: {}, urlOverrides: {}, overrides: {},
    barAppItems: [], filterList: [], ocrMulti: [], transMulti: [],
    aiMattingEnable: false, unifyIcons: true, autoStart: false, autoElevate: false,
    backupPassword: '', backupDir: '', webdavUrl: '', webdavUser: '', webdavPass: '',
    ocrEnable: false, transEnable: false, gridEnable: false,
    lastEngine: '百度', iconSize: 32, alpha: 100, delayMs: 0
  };
  function answer(cmd) {
    if (cmd === 'get_config') return CONF;
    if (cmd === 'log_msg') return null;
    if (/_list$|_models$|_dirs$|_items$/.test(cmd)) return [];
    if (cmd === 'clip_hist_cfg') return { enabled: false, max: 30, persist: false };
    return null;
  }
  window.ipc = {
    postMessage: function (s) {
      var m;
      try { m = JSON.parse(s); } catch (e) { return; }
      if (m.kind === 'emit') return;
      var v = answer(m.cmd, m.args);
      setTimeout(function () {
        try { window.__qsIpc.resolve(m.id, true, v); } catch (e) { }
      }, 0);
    }
  };
  /* CSP 违规全量收集：比翻控制台可靠（控制台只留一条汇总）。 */
  window.__cspViolations = [];
  document.addEventListener('securitypolicyviolation', function (e) {
    window.__cspViolations.push({
      dir: e.violatedDirective, blocked: e.blockedURI,
      src: e.sourceFile, line: e.lineNumber, sample: (e.sample || '').slice(0, 120)
    });
  });
  window.__pageErrors = [];
  window.addEventListener('error', function (e) {
    window.__pageErrors.push(String(e.message || e.error || e));
  });
  window.addEventListener('unhandledrejection', function (e) {
    window.__pageErrors.push('rejection: ' + String(e.reason && e.reason.message || e.reason));
  });
})();
`;
const INJECT = BRIDGE + '\n' + STUB;

let seq = 0;
function cdp(ws, method, params) {
    const id = ++seq;
    return new Promise((resolve, reject) => {
        const to = setTimeout(() => reject(new Error(method + ' 超时')), 30000);
        const onMsg = (ev) => {
            let m;
            try { m = JSON.parse(ev.data); } catch (e) { return; }
            if (m.id !== id) return;
            clearTimeout(to);
            ws.removeEventListener('message', onMsg);
            m.error ? reject(new Error(method + ': ' + m.error.message)) : resolve(m.result);
        };
        ws.addEventListener('message', onMsg);
        ws.send(JSON.stringify({ id, method, params: params || {} }));
    });
}
const ev = async (ws, expression) => {
    const r = await cdp(ws, 'Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) {
        const d = r.exceptionDetails;
        return 'ERR ' + (d.exception ? d.exception.description : d.text);
    }
    return r.result.value;
};
async function until(ws, expression, ms) {
    const t0 = Date.now();
    while (Date.now() - t0 < (ms || 20000)) {
        const v = await ev(ws, expression);
        if (v === true) return true;
        await sleep(200);
    }
    return false;
}

/* `ui/` 下全部 13 个 HTML（其中 11 个含内联 `<script>` 块，合计 15 段、
 * 去重后 14 个 hash —— 与 `src/t.rs` 的 `内联脚本哈希数量与仓库一致` 钉的
 * 14 一致；`index.html` / `settings.html` 全走外链脚本）。
 * 这里是**穷举**而不是抽样：漏一个页面就等于那条链没验。 */
const PAGES = [
    'index.html', 'settings.html', 'ocr.html', 'iconedit.html', 'trans.html',
    'update.html', 'gridpreview.html', 'lock.html', 'qr.html', 'qrgen.html',
    'toast.html', 'region.html', 'picker.html',
];

(async () => {
    /* 1) 起 HTTP 服务器（真实 CSP） */
    const py = spawn('python', [path.join(__dirname, 'serve.py'), UI, String(HTTP_PORT)],
        { cwd: __dirname, stdio: ['ignore', 'pipe', 'pipe'] });
    let pyErr = '';
    py.stderr.on('data', (d) => { pyErr += String(d); });
    await sleep(1200);
    /* serve.py 会把算出来的 hash 打到 stderr（那是它的正常输出，不是错误）——
     * 只在服务器真的连不上时才当失败。 */
    let srvOk = false;
    try { const r = await fetch('http://127.0.0.1:' + HTTP_PORT + '/index.html'); srvOk = r.ok; } catch (e) { }
    if (!srvOk) { rec('✗ serve.py 起不来：' + pyErr.slice(0, 600)); process.exit(2); }
    const hashLines = pyErr.split('\n').filter((l) => l.startsWith('HASH sha256-'));
    rec(`serve.py 现算的 hash：${hashLines.length} 个`);

    /* 2) 起 Edge headless */
    try { fs.rmSync(UDIR, { recursive: true, force: true }); } catch (e) { }
    const edge = spawn(EDGE, [
        '--headless=new',
        '--remote-debugging-port=' + CDP_PORT,
        '--user-data-dir=' + UDIR,
        '--no-first-run', '--no-default-browser-check',
        '--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection',
        '--disable-gpu-sandbox',
        '--window-size=1400,1000',
        'about:blank',
    ], { stdio: 'ignore' });

    let ws = null;
    const t0 = Date.now();
    while (Date.now() - t0 < 30000) {
        try {
            const r = await fetch('http://127.0.0.1:' + CDP_PORT + '/json/list');
            const ts = await r.json();
            const hit = ts.find((t) => t.type === 'page');
            if (hit) {
                ws = new WebSocket(hit.webSocketDebuggerUrl);
                await new Promise((res, rej) => {
                    ws.addEventListener('open', res, { once: true });
                    ws.addEventListener('error', () => rej(new Error('ws')));
                });
                break;
            }
        } catch (e) { /* 还没起来 */ }
        await sleep(300);
    }
    if (!ws) { rec('✗ 连不上 Edge CDP'); py.kill(); edge.kill(); process.exit(2); }

    await cdp(ws, 'Page.enable');
    await cdp(ws, 'Runtime.enable');
    /* Memory 域在页面 target 上没有 enable；getDOMCounters 直接调就行。 */
    const domCounters = async () => {
        try { return await cdp(ws, 'Memory.getDOMCounters'); }
        catch (e) { return { documents: 0, nodes: 0, jsEventListeners: 0 }; }
    };
    await cdp(ws, 'Page.addScriptToEvaluateOnNewDocument', { source: INJECT });

    rec('被测：真实 ui/*.html + serve.py 现算的真实 CSP 头');
    rec('内核：' + (await cdp(ws, 'Browser.getVersion')).product);
    rec('');

    /* 3) 逐页加载，统计 CSP 违规 */
    let bad = 0;
    let missing = 0;
    const rows = [];
    for (const page of PAGES) {
        const url = 'http://127.0.0.1:' + HTTP_PORT + '/' + page;
        if (!fs.existsSync(path.join(UI, page))) { missing++; rows.push([page, '✗ 文件不存在', '']); continue; }
        await cdp(ws, 'Page.navigate', { url });
        await until(ws, "document.readyState === 'complete'", 15000);
        await sleep(900);
        const v = await ev(ws, 'JSON.stringify(window.__cspViolations || [])');
        const errs = await ev(ws, 'JSON.stringify(window.__pageErrors || [])');
        let viol = [], pe = [];
        try { viol = JSON.parse(v); } catch (e) { }
        try { pe = JSON.parse(errs); } catch (e) { }
        const bridgeOk = await ev(ws, "!!(window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function')");
        const tag = viol.length ? '✗' : '✓';
        if (viol.length) bad++;
        rows.push([page, `${tag} CSP 违规 ${viol.length} 条 / 页面报错 ${pe.length} 条 / 桥 ${bridgeOk ? '在' : '缺'}`,
            viol.length ? JSON.stringify(viol[0]) : (pe.length ? String(pe[0]).slice(0, 140) : '')]);
    }
    for (const r of rows) rec(`  ${r[0].padEnd(20)} ${r[1]}  ${r[2]}`);

    /* 4) 设置页「全部引擎」：真铺一次，量 DOM / JS 堆 */
    rec('');
    rec('---------- 设置页「全部引擎」实测 ----------');
    await cdp(ws, 'Page.navigate', { url: 'http://127.0.0.1:' + HTTP_PORT + '/settings.html' });
    await until(ws, "document.readyState === 'complete'", 15000);
    await until(ws, "typeof CATALOG === 'object' && !!CATALOG.categories && !!window.CONF", 25000);
    await sleep(500);

    const before = await domCounters();
    const heapBefore = await ev(ws, 'Math.round(performance.memory.usedJSHeapSize/1048576*10)/10');

    const clicked = await ev(ws, `(function(){
        var b=document.querySelector('#tabs button[data-tab="engines"]');
        if(!b) return 'no-tab';
        b.click();
        var c=[].slice.call(document.querySelectorAll('#allGrpNav .eng-nav-item'))
            .find(function(x){return x.textContent.indexOf('全部引擎')>=0;});
        if(!c) return 'no-all';
        c.click();
        return 'ok';
    })()`);
    const ok = await until(ws, "document.querySelectorAll('#allList .item').length > 100", 25000);
    await sleep(1500);

    const nRows = await ev(ws, "document.querySelectorAll('#allList .item').length");
    const nImgs = await ev(ws, "document.querySelectorAll('#allList img').length");
    const after = await domCounters();
    const heapAfter = await ev(ws, 'Math.round(performance.memory.usedJSHeapSize/1048576*10)/10');
    const viol2 = await ev(ws, 'JSON.stringify(window.__cspViolations || [])');
    let v2 = [];
    try { v2 = JSON.parse(viol2); } catch (e) { }

    rec(`点「全部引擎」：${clicked}；铺出 ${ok ? '成功' : '失败'}`);
    rec(`行数 ${nRows}，图标 ${nImgs} 张`);
    rec(`DOM 节点：${before.nodes} → ${after.nodes}（列表占 ${after.nodes - before.nodes}）`);
    rec(`JS 堆：${heapBefore} MB → ${heapAfter} MB（列表占 ${(heapAfter - heapBefore).toFixed(1)} MB）`);
    rec(`铺列表期间 CSP 违规：${v2.length} 条` + (v2.length ? '  ' + JSON.stringify(v2[0]) : ''));

    /* 5) ExecuteScript ≡ Runtime.evaluate 在 CSP 下照常工作（这里已经在用了，
     *    再显式断言一次：注入的 bridge 也能调命令） */
    const bridgeCall = await ev(ws, "window.__TAURI__.core.invoke('get_config').then(function(c){return c && c.version;})");
    rec(`bridge.js 调命令：${bridgeCall === '3.0.3' ? '✓ 返回 version=3.0.3' : '✗ ' + bridgeCall}`);

    rec('');
    rec('---------- 结论 ----------');
    rec(`CSP 违规页面数：${bad} / ${PAGES.length}（缺失 ${missing}）`);
    rec(`「全部引擎」能铺出来：${ok ? '是' : '否'}`);
    rec('');
    rec('H3 判读：虚拟滚动唯一能省的就是上面那个「DOM 节点 / JS 堆」增量。');

    try { ws.close(); } catch (e) { }
    try { edge.kill(); } catch (e) { }
    try { py.kill(); } catch (e) { }
    await sleep(500);
    try { fs.rmSync(UDIR, { recursive: true, force: true }); } catch (e) { }
    process.exit(bad || missing || !ok ? 1 : 0);
})();
