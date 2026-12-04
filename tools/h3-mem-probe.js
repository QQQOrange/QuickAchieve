/* ============================================================================
 *  H3：设置页「全部引擎」长列表的内存实测
 *
 *  为什么需要它：`tools/archive/r75-mem-states.js`（2026-11 那次）量出「铺满全部引擎
 *  再 +150MB」，评估报告据此把「虚拟滚动」列为高优先级。但那份数据早于
 *  `iconNode()` 里加的 `loading="lazy"` + `decoding="async"`（r75 同期落地），
 *  也早于 `settings.css` 里那次 `content-visibility` 撤回实验 —— 也就是说
 *  **H3 的收益前提可能已经过期**。动滚动 / 拖拽 / 字母索引之前先把当前数字
 *  量出来，别拿一个 2026-11 的数去改 2026-12 的代码。
 *
 *  量法与 r75 一致（整棵进程树 WS / 私有页），另外补三项 r75 没量的：
 *    · DOM 节点数（`Memory.getDOMCounters`）—— 虚拟滚动真正能省的就是它；
 *    · JS 堆（`performance.memory`）；
 *    · 铺列表本身的耗时（`performance.now()` 包住 renderAllList）。
 *
 *  用法：node tools/h3-mem-probe.js [exe路径]
 *  输出：tools/h3-mem-probe.txt
 * ========================================================================== */
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn, execSync } = require('child_process');

const ROOT = path.join(__dirname, '..');
const EXE = process.argv[2] || path.join(ROOT, 'target', 'release', 'QuickAchieve.exe');
const OUT = path.join(__dirname, 'h3-mem-probe.txt');
const WV_BASE = '--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection'
    + ' --disable-gpu-sandbox --remote-debugging-port=';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const L = [];
const rec = (s) => { L.push(s); console.log(s); try { fs.writeFileSync(OUT, L.join('\n'), 'utf8'); } catch (e) { } };

let PORT = 0, id = 0;
function cdp(ws, m, p) {
    return new Promise((res, rej) => {
        const i = ++id;
        const timer = setTimeout(() => { ws.removeEventListener('message', on); rej(new Error('CDP 超时：' + m)); }, 30000);
        const on = (e) => {
            let x; try { x = JSON.parse(e.data); } catch (err) { return; }
            if (!x || x.id !== i) return;
            clearTimeout(timer);
            ws.removeEventListener('message', on);
            x.error ? rej(new Error(m + ': ' + x.error.message)) : res(x.result);
        };
        ws.addEventListener('message', on);
        ws.send(JSON.stringify({ id: i, method: m, params: p || {} }));
    });
}
const ev = async (ws, e) => {
    const r = await cdp(ws, 'Runtime.evaluate', { expression: e, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) {
        return 'ERR ' + (r.exceptionDetails.exception
            ? r.exceptionDetails.exception.description : r.exceptionDetails.text);
    }
    return r.result.value;
};
async function connect(sub, ms) {
    const t0 = Date.now();
    while (Date.now() - t0 < (ms || 40000)) {
        try {
            const r = await fetch('http://127.0.0.1:' + PORT + '/json/list');
            const ts = await r.json();
            const hit = ts.find((t) => t.type === 'page' && (t.url || '').indexOf(sub) >= 0);
            if (hit) {
                const ws = new WebSocket(hit.webSocketDebuggerUrl);
                await new Promise((res, rej) => {
                    ws.addEventListener('open', res, { once: true });
                    ws.addEventListener('error', () => rej(new Error('ws')));
                });
                return ws;
            }
        } catch (e) { /* 还没起来 */ }
        await sleep(300);
    }
    return null;
}
async function until(ws, expr, ms) {
    const t0 = Date.now();
    while (Date.now() - t0 < (ms || 20000)) {
        if (await ev(ws, expr) === true) return true;
        await sleep(250);
    }
    return false;
}
async function freePort() {
    const net = require('net');
    return await new Promise((res, rej) => {
        const s = net.createServer(); s.on('error', rej);
        s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); });
    });
}
function treeMem(pid) {
    try {
        const out = execSync(
            `powershell -NoProfile -ExecutionPolicy Bypass -File "${path.join(__dirname, '_ws-tree.ps1')}" ${pid}`,
            { encoding: 'utf8', timeout: 60000 }).trim();
        const [ws, priv, n] = out.split(/\s+/);
        return { ws: parseFloat(ws), priv: parseFloat(priv), n: parseInt(n, 10) };
    } catch (e) { return { ws: NaN, priv: NaN, n: 0 }; }
}
const heap = async (ws) => await ev(ws,
    "(performance.memory && performance.memory.usedJSHeapSize) ? Math.round(performance.memory.usedJSHeapSize/1048576*10)/10 : null");
const domCounters = async (ws) => {
    try {
        const r = await cdp(ws, 'Memory.getDOMCounters');
        return { docs: r.documents, nodes: r.nodes, jsEvents: r.jsEventListeners };
    } catch (e) { return { docs: 0, nodes: 0, jsEvents: 0 }; }
};

(async () => {
    if (!fs.existsSync(EXE)) { rec('找不到 ' + EXE + ' —— 先跑 cargo build --release'); process.exit(1); }
    rec('被测 exe：' + EXE);
    rec('时间：' + new Date().toISOString());
    rec('');

    PORT = await freePort();
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'qs-h3-'));
    const env = Object.assign({}, process.env, {
        APPDATA: tmp, LOCALAPPDATA: tmp, QS_DEBUG: '1',
        QS_INSTANCE_TAG: 'h3' + Date.now().toString(36),
        WEBVIEW2_USER_DATA_FOLDER: path.join(tmp, 'wv2'),
        QS_T_WV_ARGS: WV_BASE + PORT,
    });

    // ① 只有横条（没开设置页）—— 底
    const p1 = spawn(EXE, ['--no-elevate'], { env, cwd: ROOT, stdio: 'ignore' });
    await sleep(9000);
    const s0 = treeMem(p1.pid);
    rec(`① 只有横条（没开设置页）：WS=${s0.ws} MB，私有=${s0.priv} MB，进程=${s0.n}`);
    try { execSync(`taskkill /PID ${p1.pid} /T /F`, { stdio: 'ignore' }); } catch (e) { }
    await sleep(1500);

    // ② 带设置页
    PORT = await freePort();
    env.QS_T_WV_ARGS = WV_BASE + PORT;
    env.QS_INSTANCE_TAG = 'h3b' + Date.now().toString(36);
    const p2 = spawn(EXE, ['--no-elevate', '--settings'], { env, cwd: ROOT, stdio: 'ignore' });
    const sw = await connect('settings.html');
    if (!sw) { rec('连不上设置页'); try { execSync(`taskkill /PID ${p2.pid} /T /F`, { stdio: 'ignore' }); } catch (e) { } process.exit(1); }
    try { await cdp(sw, 'Memory.enable'); } catch (e) { }
    await until(sw, "typeof CATALOG === 'object' && !!CATALOG.categories", 30000);
    await sleep(2500);
    const s1 = treeMem(p2.pid);
    const d1 = await domCounters(sw);
    rec(`② 设置页刚打开（默认空列表）：WS=${s1.ws} MB，私有=${s1.priv} MB，进程=${s1.n}，JS 堆=${await heap(sw)} MB，DOM 节点=${d1.nodes}`);

    // ③ 切到引擎页 + 铺满全部引擎
    try { await cdp(sw, 'Page.bringToFront'); } catch (e) { }
    await ev(sw, "document.querySelector('#tabs button[data-tab=\"engines\"]').click()");
    await sleep(600);
    await ev(sw, `(function(){var c=[].slice.call(document.querySelectorAll('#allGrpNav .eng-nav-item')).find(function(b){return b.textContent==='全部引擎';});if(c)c.click();return !!c;})()`);
    await until(sw, "document.querySelectorAll('#allList .item').length > 100", 25000);
    await sleep(3000);
    const s2 = treeMem(p2.pid);
    const d2 = await domCounters(sw);
    const rows = await ev(sw, "document.querySelectorAll('#allList .item').length");
    const imgs = await ev(sw, "document.querySelectorAll('#allList img').length");
    rec(`③ 铺满全部引擎（${rows} 行 + ${imgs} 张图）：WS=${s2.ws} MB，私有=${s2.priv} MB，进程=${s2.n}，JS 堆=${await heap(sw)} MB，DOM 节点=${d2.nodes}`);

    // ③b 铺列表本身的耗时（连做 5 次取中位数，避开首次 JIT）
    const ms = await ev(sw, `(function(){
        var b=document.getElementById('allList'); var t=[];
        for (var i=0;i<5;i++){ invalidateAllList(); var a=performance.now(); renderAllList(); b.offsetHeight; t.push(performance.now()-a); }
        t.sort(function(x,y){return x-y;});
        return Math.round(t[2]*10)/10;
    })()`);
    rec(`③b renderAllList 铺一次的中位耗时：${ms} ms`);

    // ④ 清空列表 DOM
    await ev(sw, "(function(){var b=document.getElementById('allList');if(b)b.textContent='';return document.querySelectorAll('#allList .item').length;})()");
    await sleep(2500);
    const s3 = treeMem(p2.pid);
    const d3 = await domCounters(sw);
    rec(`④ 清空列表 DOM 之后：WS=${s3.ws} MB，私有=${s3.priv} MB，进程=${s3.n}，JS 堆=${await heap(sw)} MB，DOM 节点=${d3.nodes}`);

    // ⑤ 重画回来
    await ev(sw, "invalidateAllList(); renderAllList()");
    await until(sw, "document.querySelectorAll('#allList .item').length > 100", 25000);
    await sleep(2500);
    const s4 = treeMem(p2.pid);
    rec(`⑤ 重画回来（${await ev(sw, "document.querySelectorAll('#allList .item').length")} 行）：WS=${s4.ws} MB，私有=${s4.priv} MB，进程=${s4.n}，JS 堆=${await heap(sw)} MB`);

    rec('');
    rec('---------- 结论 ----------');
    rec(`设置页本身（①→②）：WS +${(s1.ws - s0.ws).toFixed(1)} MB，私有 +${(s1.priv - s0.priv).toFixed(1)} MB`);
    rec(`引擎列表（②→③）：WS +${(s2.ws - s1.ws).toFixed(1)} MB，私有 +${(s2.priv - s1.priv).toFixed(1)} MB，DOM 节点 +${d2.nodes - d1.nodes}`);
    rec(`清空列表能放掉（③→④）：WS ${(s3.ws - s2.ws).toFixed(1)} MB，私有 ${(s3.priv - s2.priv).toFixed(1)} MB，DOM 节点 ${d3.nodes - d2.nodes}`);
    rec(`重画回来是否成功（④→⑤）：${s4.ws > 0 ? '是' : '否'}`);
    rec('');
    rec('判读：虚拟滚动能省的上限 ≈ 「引擎列表（②→③）」那一行；');
    rec('      如果它已经只有几十 MB，就不值得为它改滚动 / 拖拽 / 字母索引。');

    try { execSync(`taskkill /PID ${p2.pid} /T /F`, { stdio: 'ignore' }); } catch (e) { }
    await sleep(800);
    try { fs.rmSync(tmp, { recursive: true, force: true }); } catch (e) { }
})();
