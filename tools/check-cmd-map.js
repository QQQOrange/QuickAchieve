const fs = require('fs'), path = require('path');
const root = process.cwd();
// 1) 后端命令名
//
// v3.0.3：以前只读 `src/main.rs`。main.rs 按域拆分之后命令壳搬进了
// `src/shortcuts.rs` 这类独立模块，只扫一个文件会把搬走的命令全判成
// "前端调了、后端没有" —— 正好是发布前最该拦住的那类问题，却由工具自己
// 制造出来。现在扫 `src/` 下所有 `.rs`，并顺手记下每条命令住在哪个文件，
// 拆分时能直接看出"这条命令搬没搬、搬到哪了"。
const srcDir = path.join(root, 'src');
const cmds = new Set();
const where = new Map();
for (const f of fs.readdirSync(srcDir).filter((n) => /\.rs$/.test(n)).sort()) {
    const rs = fs.readFileSync(path.join(srcDir, f), 'utf8').split(/\r?\n/);
    for (let i = 0; i < rs.length; i++) {
        if (/^\s*#\[crate::t::command\]/.test(rs[i])) {
            // 属性和注释都可能夹在中间（layout_bar 就是这样），往后找几行
            for (let j = i + 1; j < Math.min(i + 9, rs.length); j++) {
                const m = rs[j].match(/^\s*(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z0-9_]+)/);
                if (m) { cmds.add(m[1]); where.set(m[1], f); break; }
            }
        }
    }
}
// 2) 前端调用的命令名
//
// ⚠ v3.0.5：以前只扫 `ui/`。但 `src/bridge.js` 是**注入到每个页面的运行时垫层**，
// 它自己也 `invoke('__qs_window_op', …)` —— 而这条命令在 Rust 侧整整零实现了两
// 年都没人发现（锁屏窗 / 更新窗因此拖不动，两处 `try/catch` 把"未知命令"吞了）。
// 漏扫它，正是这个 bug 能活这么久的直接原因：门禁看不见的东西不会被拦。
const uiDir = path.join(root,'ui');
const files = fs.readdirSync(uiDir).filter(f=>/\.(js|html)$/.test(f));
const used = new Map();
function scanFile(fullPath, tag) {
  const s = fs.readFileSync(fullPath,'utf8');
  for (const m of s.matchAll(/invoke\(\s*['"]([a-zA-Z0-9_]+)['"]/g)) {
    if (!used.has(m[1])) used.set(m[1], new Set());
    used.get(m[1]).add(tag);
  }
}
for (const f of files) scanFile(path.join(uiDir,f), 'ui/'+f);
// 垫层：它不是页面，但没有它的话上面那条 `__qs_window_op` 就永远查不出来。
const bridgePath = path.join(root,'src','bridge.js');
if (fs.existsSync(bridgePath)) scanFile(bridgePath, 'src/bridge.js');
const missing = [...used.keys()].filter(k=>!cmds.has(k)).sort();
console.log('后端命令 ' + cmds.size + ' 个；前端 invoke 了 ' + used.size + ' 个不同命令');
{
  // 分布：拆 main.rs 时用它确认"这一批真的搬走了"，也方便发现某个模块悄悄又胖了
  const per = new Map();
  for (const f of where.values()) per.set(f, (per.get(f) || 0) + 1);
  const rows = [...per.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  console.log('  分布：' + rows.map(([f, n]) => `${f} ${n}`).join(' · '));
}
console.log('');
console.log('=== 前端调用但后端没有（点了会失败）===');
if (!missing.length) console.log('  无');
for (const k of missing) console.log('  ' + k + '  ← ' + [...used.get(k)].join(', '));

const unused = [...cmds].filter(c=>!used.has(c)).sort();
console.log('');
console.log('=== 后端有、前端没直接 invoke（可能由别处调用，仅供参考）===');
console.log('  ' + unused.length + ' 个: ' + unused.slice(0,40).join(', '));

// 缺一个 = 界面上有个按钮点了不会动，发布前就该拦下来
if (missing.length) {
  console.log('');
  console.log('[FAIL] 有 ' + missing.length + ' 个前端调用没有对应后端命令');
  process.exit(1);
}
console.log('');
console.log('[OK] 前端 invoke 与后端命令表一致');
