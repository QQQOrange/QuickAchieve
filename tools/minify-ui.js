#!/usr/bin/env node
/* ============================================================
 *  构建期前端 minify（保守版）
 * ============================================================
 *
 *  为什么要有它：前端 3.38 MB 里 .js/.css 占 54%，其中**注释**是大头
 *  （这个仓库的注释密度很高，而且很多是「为什么这么写」的现场记录）。
 *  实测：只删注释 + 去行尾空白 + 去空行，deflate 之后净省 15.3%（241 KB）。
 *
 *  为什么**不做**变量重命名 / 跨行合并 / 死代码消除：
 *    · 跨行合并会踩 ASI（自动分号插入）—— 删掉换行，`return` 后面跟个换行
 *      再跟表达式就变成 `return;` 了，这种 bug 编译期和 jsdom 都很难抓到；
 *    · 重命名要完整解析 AST，而这个仓库的脚本是**无打包的原生 JS**
 *      （顶层 let/const 靠 `window.QSBar` 桥互相取用），重命名极易踩跨脚本可见性；
 *    · 收益几乎全在注释上（实测保守版和激进版 deflate 后只差 0.0%）。
 *
 *  所以策略是：**保留所有换行**，只删注释、去行尾空白、去空行。
 *  代价是体积收益比真 minifier 小，但风险接近零。
 *
 *  用法：
 *    node tools/minify-ui.js --src ui --out <目录>   minify 到指定目录
 *    node tools/minify-ui.js --check                 minify 后临时顶替 ui/，
 *                                                    跑一遍 check-all 再还原
 *    node tools/minify-ui.js --stats                 只打印体积对比
 *
 *  ⚠ `--check` 会**临时把工作区的 ui/ 换掉**（mv 而非 cp，测完还原）。
 *    中途被 kill 会把 ui/ 留在 minify 状态 —— 所以它会打印还原结果和 md5，
 *    并且失败时把还原指令直接打在屏幕上。
 */
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { execFileSync } = require('child_process');

const ROOT = path.resolve(__dirname, '..');

/* ---------------------------------------------------------------- 词法扫描 */

/** `/` 出现在这些字符之后时，它是**正则字面量**的开头，而不是除号。 */
const REGEX_AFTER = '(,=:[!&|?{};+-*%~^<>';
/** `/` 出现在这些关键字之后时，也是正则开头。 */
const REGEX_KEYWORDS = new Set([
    'return', 'typeof', 'instanceof', 'in', 'of', 'new', 'delete', 'void',
    'case', 'do', 'else', 'yield', 'await', 'throw',
]);

/** 从 i（引号位置）扫到字符串结束，返回结束下标（不含）。 */
function readString(src, i) {
    const q = src[i];
    let j = i + 1;
    const n = src.length;
    if (q === '`') {
        /* 模板字符串：`${ ... }` 里可以嵌套任意表达式（可能有引号、反引号），
         * 必须递归进去，否则 `${x ? `a` : 'b'}` 里的引号会把字符串提前结束。 */
        while (j < n) {
            const c = src[j];
            if (c === '\\') { j += 2; continue; }
            if (c === '`') return j + 1;
            if (c === '$' && src[j + 1] === '{') {
                j = readTemplateExpr(src, j + 2);
                continue;
            }
            j++;
        }
        return n;
    }
    while (j < n) {
        const c = src[j];
        if (c === '\\') { j += 2; continue; }
        if (c === q) return j + 1;
        if (c === '\n') return j;      // 普通字符串不能跨行：说明判错了，止损
        j++;
    }
    return n;
}

/** 从 `${` 之后扫到配对的 `}`，返回 `}` 的下标 + 1。 */
function readTemplateExpr(src, i) {
    let depth = 1;
    let j = i;
    const n = src.length;
    while (j < n && depth > 0) {
        const c = src[j];
        if (c === '"' || c === "'" || c === '`') { j = readString(src, j); continue; }
        if (c === '{') depth++;
        else if (c === '}') depth--;
        j++;
    }
    return j;
}

/** 从 i（`/` 位置）扫到正则结束，返回结束下标（不含）。 */
function readRegex(src, i) {
    let j = i + 1;
    const n = src.length;
    let inClass = false;
    while (j < n) {
        const c = src[j];
        if (c === '\\') { j += 2; continue; }
        if (c === '\n') return i + 1;   // 正则不能跨行：判错了，当除号处理
        if (c === '[') inClass = true;
        else if (c === ']') inClass = false;
        else if (c === '/' && !inClass) { j++; break; }
        j++;
    }
    while (j < n && /[gimsuyvd]/.test(src[j])) j++;   // flags
    return j;
}

function isRegexStart(prevChar, prevWord) {
    if (prevWord && REGEX_KEYWORDS.has(prevWord)) return true;
    if (!prevChar) return true;
    return REGEX_AFTER.includes(prevChar);
}

/** 删注释。保留所有换行 —— 靠它避开 ASI。 */
function stripComments(src) {
    let out = '';
    let i = 0;
    const n = src.length;
    let prevChar = '';
    let prevWord = '';
    while (i < n) {
        const c = src[i];
        if (c === '/' && src[i + 1] === '*') {
            const j = src.indexOf('*/', i + 2);
            /* 块注释里可能有换行，删掉会改变行号 —— 换成等量换行，
             * 这样报错定位仍然对得上原文件。 */
            const body = src.slice(i, j < 0 ? n : j + 2);
            out += body.replace(/[^\n]/g, '');
            i = j < 0 ? n : j + 2;
            continue;
        }
        if (c === '/' && src[i + 1] === '/') {
            const j = src.indexOf('\n', i);
            i = j < 0 ? n : j;          // 换行本身留给下一轮
            continue;
        }
        if (c === '"' || c === "'" || c === '`') {
            const j = readString(src, i);
            out += src.slice(i, j);
            prevChar = src[j - 1];
            prevWord = '';
            i = j;
            continue;
        }
        if (c === '/' && isRegexStart(prevChar, prevWord)) {
            const j = readRegex(src, i);
            out += src.slice(i, j);
            prevChar = '/';
            prevWord = '';
            i = j;
            continue;
        }
        out += c;
        if (!/\s/.test(c)) {
            prevChar = c;
            prevWord = /[A-Za-z0-9_$]/.test(c) ? prevWord + c : '';
        }
        i++;
    }
    return out;
}

/** 去行尾空白 + 去空行。**不合并任何两行。** */
function tidyLines(src) {
    return src.split('\n')
        .map((l) => l.replace(/[ \t]+$/, ''))
        .filter((l) => l.trim() !== '')
        .join('\n');
}

function minifyJs(src) {
    return tidyLines(stripComments(src)) + '\n';
}

function minifyCss(src) {
    /* CSS 没有字符串里藏 `/*` 的习惯（`url()` / `content:` 里的引号内容极少含它），
     * 但保险起见还是先按字符串切一遍。 */
    let out = '';
    let i = 0;
    const n = src.length;
    while (i < n) {
        const c = src[i];
        if (c === '/' && src[i + 1] === '*') {
            const j = src.indexOf('*/', i + 2);
            const body = src.slice(i, j < 0 ? n : j + 2);
            out += body.replace(/[^\n]/g, '');
            i = j < 0 ? n : j + 2;
            continue;
        }
        if (c === '"' || c === "'") {
            const j = readString(src, i);
            out += src.slice(i, j);
            i = j;
            continue;
        }
        out += c;
        i++;
    }
    return tidyLines(out) + '\n';
}

/* ---------------------------------------------------------------- 文件遍历 */

function walk(dir, base, out) {
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
        const p = path.join(dir, ent.name);
        if (ent.isDirectory()) walk(p, base, out);
        else if (ent.isFile()) out.push([path.relative(base, p).split(path.sep).join('/'), p]);
    }
    return out;
}

/** 按 rel 排序。比较函数必须对相等返回 0 —— 写成 `a < b ? -1 : 1` 的话，
 *  结果会依赖 `readdirSync` 的返回顺序，同一个目录两次算出的指纹不一样
 *  （排查「ui/ 是不是被改坏了」时，这种假阳性很要命）。 */
function byRel(a, b) {
    return a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0;
}

function minifyTree(srcDir, outDir) {
    const files = walk(srcDir, srcDir, []).sort(byRel);
    const stats = { total: 0, before: 0, after: 0, js: 0, css: 0 };
    for (const [rel, abs] of files) {
        const data = fs.readFileSync(abs);
        const ext = path.extname(rel).toLowerCase();
        let out = data;
        if (ext === '.js') {
            out = Buffer.from(minifyJs(data.toString('utf8')), 'utf8');
            stats.js++;
        } else if (ext === '.css') {
            out = Buffer.from(minifyCss(data.toString('utf8')), 'utf8');
            stats.css++;
        }
        const dst = path.join(outDir, rel);
        fs.mkdirSync(path.dirname(dst), { recursive: true });
        fs.writeFileSync(dst, out);
        stats.total++;
        stats.before += data.length;
        stats.after += out.length;
    }
    return stats;
}

function dirHash(dir) {
    const h = crypto.createHash('sha256');
    for (const [rel, abs] of walk(dir, dir, []).sort(byRel)) {
        h.update(rel);
        h.update(fs.readFileSync(abs));
    }
    return h.digest('hex').slice(0, 16);
}

function fmt(n) {
    return (n / 1048576).toFixed(2) + ' MB';
}

/* ---------------------------------------------------------------- 子命令 */

function arg(name) {
    const i = process.argv.indexOf(name);
    return i >= 0 ? process.argv[i + 1] : null;
}

function main() {
    if (process.argv.includes('--stats')) {
        const tmp = path.join(require('os').tmpdir(), 'qa-min-stats-' + process.pid);
        fs.rmSync(tmp, { recursive: true, force: true });
        const st = minifyTree(path.join(ROOT, 'ui'), tmp);
        console.log('文件 ' + st.total + ' 个（js ' + st.js + ' / css ' + st.css + '）');
        console.log('原始 ' + fmt(st.before) + ' → minify 后 ' + fmt(st.after)
            + '（省 ' + fmt(st.before - st.after) + '）');
        fs.rmSync(tmp, { recursive: true, force: true });
        return 0;
    }

    if (process.argv.includes('--check')) {
        return check();
    }

    const src = path.resolve(arg('--src') || path.join(ROOT, 'ui'));
    const out = arg('--out');
    if (!out) {
        console.error('要 --out <目录> 或 --check / --stats');
        return 1;
    }
    const st = minifyTree(src, path.resolve(out));
    console.log('minify ' + st.total + ' 个文件：' + fmt(st.before) + ' → ' + fmt(st.after));
    return 0;
}

/**
 * minify 一遍 → 临时顶替 ui/ → 跑 check-all → 无论如何都还原。
 *
 * 为什么用「顶替」而不是改 test-ui.js 让它认环境变量：test-ui.js 有 1400+ 行、
 * 里面几十处写死了 `ui/xxx`，改它等于改测试本身 —— 而测试是要独立可信的。
 * 顶替法一行测试代码都不用动。
 */
function check() {
    const ui = path.join(ROOT, 'ui');
    const stash = path.join(ROOT, 'ui.__orig');
    const tmp = path.join(ROOT, 'ui.__min');

    if (fs.existsSync(stash) || fs.existsSync(tmp)) {
        console.error('上次 --check 没跑完：' + stash + ' 或 ' + tmp + ' 还在。');
        console.error('还原：删掉 ui/，把 ui.__orig 改名成 ui，再删掉 ui.__min。');
        return 1;
    }
    /* 动手之前先确认 ui/ 是**原始**的。minify 过的 ui/ 里没有任何块注释 ——
     * 万一工作区已经停在 minify 状态（比如上一次被 kill），再顶替一次就会把
     * 唯一一份原始文件覆盖掉。这个检查花 10 毫秒，省掉的是一次事故。 */
    const probe = path.join(ui, 'bar.js');
    if (fs.existsSync(probe) && !fs.readFileSync(probe, 'utf8').includes('/*')) {
        console.error('ui/bar.js 里没有块注释 —— ui/ 看起来已经是 minify 过的。');
        console.error('拒绝继续：先确认 ui/ 是原始文件，再跑 --check。');
        return 1;
    }

    const before = dirHash(ui);
    console.log('ui/ 指纹 ' + before);

    const st = minifyTree(ui, tmp);
    console.log('minify ' + st.total + ' 个文件：' + fmt(st.before) + ' → ' + fmt(st.after));

    let code = 1;
    let restored = false;
    try {
        fs.renameSync(ui, stash);
        fs.renameSync(tmp, ui);
        console.log('已顶替 ui/，跑 check-all ...');
        const out = execFileSync(process.execPath, [path.join(ROOT, 'tools/check-all.js')],
            { cwd: ROOT, encoding: 'utf8' });
        process.stdout.write(out);
        code = 0;
    } catch (e) {
        if (e.stdout) process.stdout.write(e.stdout);
        if (e.stderr) process.stderr.write(e.stderr);
        console.error('minify 后的 ui/ 没通过自检。');
    } finally {
        /* 还原：删掉 minify 版，再把原始版从 stash 搬回来。
         *
         * 为什么敢先删：stash（`ui.__orig`）从头到尾都保留着**原始**文件，
         * 删掉顶替的那份不会丢东西 —— 任何一步被 kill，原始文件都还在 stash 里。
         *
         * 为什么不用「先 rename 到 parked 再搬」：parked 一旦因为句柄占用
         * 没删干净，下一次重试的 `renameSync(ui, parked)` 就会撞上「目标非空」，
         * 于是每一次重试都失败，反而把工作区留在 minify 状态。
         *
         * EPERM 重试：jsdom 跑完不会立刻放掉目录句柄，Windows 上删/搬会报 EPERM。
         * 等一小会儿再试，别因为这个把工作区留在 minify 状态。 */
        const restore = () => {
            if (!fs.existsSync(stash)) return;
            fs.rmSync(ui, { recursive: true, force: true });
            fs.renameSync(stash, ui);
        };
        try {
            let lastErr = null;
            for (let attempt = 0; attempt < 12; attempt++) {
                try { restore(); lastErr = null; break; }
                catch (e) {
                    lastErr = e;
                    const until = Date.now() + 500;
                    while (Date.now() < until) { /* 忙等：这里是同步流程，不能 await */ }
                }
            }
            if (lastErr) throw lastErr;
            fs.rmSync(tmp, { recursive: true, force: true });
            restored = true;
        } catch (e) {
            console.error('!! 还原失败：' + e.message);
            console.error('!! 手动还原：删掉 ui/，把 ui.__orig 改名成 ui。');
        }
    }

    if (restored) {
        const after = dirHash(ui);
        if (after === before) {
            console.log('ui/ 已还原（指纹一致 ' + after + '）');
        } else {
            console.error('!! ui/ 指纹变了：' + before + ' → ' + after);
            code = 1;
        }
    } else {
        code = 1;
    }
    return code;
}

if (require.main === module) process.exit(main());
module.exports = { minifyJs, minifyCss, stripComments };
