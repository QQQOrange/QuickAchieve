//! 把 Windows 资源（图标 + 版本信息）编进 exe，**并把前端 ui/ 压缩后一起嵌进去**。
//!
//! 为什么要嵌前端：发布出去的是一个单独的 exe（GitHub Release 只挂 `QuickAchieve.exe`），
//! 而 WebView 需要 index.html / bar.js / data/icons/*.png。以前这些文件靠
//! 「exe 同目录的 ui/」提供，找不到就回退到一个**开发者本机的绝对路径** ——
//! 换台机器就是白屏。自动更新只会下载 exe，不会带 ui/ 目录。
//!
//! 为什么压缩：前端原始 4.36 MB（图标 2.54 MB + 文本 1.82 MB），直接 include_bytes
//! 会让 exe 从 5.07 MB 涨到 9.57 MB。整包 deflate 之后约 1.8 MB，exe 约 6.9 MB。
//! 运行时首次请求时解压一次到内存（几十毫秒），之后就是个 HashMap 查表。
//!
//! 为什么还要 minify（v3.0.3）：deflate 压得掉重复，但压不掉「注释里那些
//! 只出现一次的长句」。实测只删注释 + 去行尾空白 + 去空行（**保留所有换行**，
//! 所以零 ASI 风险），deflate 之后还能再省 15.3%（约 241 KB）。
//! minify 由 `tools/minify-ui.js` 做，写到 `OUT_DIR/ui-min`，**不动工作区的 ui/**。
//! node 找不到或 minify 失败时原样内嵌 —— 构建不因为它中断。
//! minify 后的前端跑过完整自检（`node tools/minify-ui.js --check`：874 金丝雀 +
//! 56 页面冒烟 + 命令表 + 英文覆盖 + 设置项，全绿）。

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// 打包进 `ui.bundle` 时要**跳过**的相对路径（v3.0.5）。
///
/// 目前只有一条：`data/engines.json.gz`。
///
/// # 为什么它不该在仓库里
///
/// `src/engines.rs` 用 `include_bytes!` 嵌的是 **gzip 压缩后**的引擎表（原文
/// 223 KB，直接 `include_str!` 会让 exe 的 `.rdata` 涨约 190 KB）。以前这个
/// `.gz` 是**手工提交**在 `ui/data/` 里的 —— 于是引擎表有了**两个真相源**：
/// `engines.json`（前端 `bar.js` / `settings.js` 读 `iconFile` 那份）和
/// `engines.json.gz`（Rust 侧读 URL / 分类那份）。
///
/// 两个文件必然漂移，而且**漂移方向对用户是坏的**：上一轮审查实测
/// `engines.json` 里 Apache Issues 的地址被写成了
/// `.../secure/QuickAchieve.jspa`（本软件名被替换进了 URL），而 `.gz` 里是
/// 正确的 `.../secure/QuickSearch.jspa` —— 前端按 json 拼出来的链接是 404，
/// Rust 侧却是对的。同一份数据、两个答案。
///
/// # 为什么改成构建期产物
///
/// `.gz` 现在由 `build.rs` 从 `engines.json` 生成到 `OUT_DIR`，`engines.rs`
/// 用 `include_bytes!(concat!(env!("OUT_DIR"), "/engines.json.gz"))` 取。
/// 仓库里只留 `engines.json` 一份真相源，改引擎只要改它。
///
/// ⚠ **不要**为了"省掉构建期压缩"改成 `include_str!("../ui/data/engines.json")`：
/// 那样 exe 的 `.rdata` 会涨约 190 KB，而构建期 gzip 一次只要几毫秒。
///
/// ⚠ 这条排除同时覆盖 `ui/`（minify 失败时的原样内嵌路径）和 `OUT_DIR/ui-min`
/// （minify 成功时的路径）—— `walk` 对两者一视同仁地按相对路径过滤。
/// 顺带说明：minify 脚本对 `.json` 是**原样拷贝**的，所以两边内容一致，
/// 过滤掉不会造成"两种内嵌结果不同"。
const BUNDLE_EXCLUDE: &[&str] = &["data/engines.json.gz"];

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else if p.is_file() {
            if let Ok(rel) = p.strip_prefix(base) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if BUNDLE_EXCLUDE.contains(&rel.as_str()) {
                    continue;
                }
                out.push((rel, p));
            }
        }
    }
}

/// 由 `ui/data/engines.json` 生成 `OUT_DIR/engines.json.gz`（v3.0.5）。
///
/// 见 `BUNDLE_EXCLUDE` 的注释：`.gz` 不再是仓库里手工提交的产物，而是这里
/// 现压出来的 —— 引擎表从此只有 `engines.json` 一个真相源。
///
/// ⚠ 源文件**永远**读工作区的 `ui/data/engines.json`，不走 minify 出来的
/// `OUT_DIR/ui-min`：minify 对 `.json` 本来就是原样拷贝，但构建脚本不该依赖
/// "node 装没装"这种环境差异来决定引擎表的内容。
fn build_engines_gz(out_dir: &Path) {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("ui")
        .join("data")
        .join("engines.json");
    println!("cargo:rerun-if-changed=ui/data/engines.json");
    let raw = std::fs::read(&src)
        .unwrap_or_else(|e| panic!("读 {} 失败：{e}（引擎表是构建必需项，不能降级）", src.display()));
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&raw).expect("压缩引擎表失败");
    let gz = enc.finish().expect("压缩引擎表失败");
    let dst = out_dir.join("engines.json.gz");
    std::fs::write(&dst, &gz).expect("写 engines.json.gz 失败");
    println!(
        "cargo:warning=引擎表已压缩内嵌：{:.1} KB → {:.1} KB",
        raw.len() as f64 / 1024.0,
        gz.len() as f64 / 1024.0
    );
}

/// 这一版**被构建出来**的本地时间，形如 `2026-10-31 21:56:00`。
///
/// 为什么要在这里算：「关于」页有一行「版本更新时间」，用户明确要求它显示
/// **当前这一版发出去的时间**。以前 `config::BUILT_AT` 写的是
/// `option_env!("QS_BUILD_STAMP")`，但**从来没有人注入过这个变量** ——
/// 于是那一行永远显示"未知"。
///
/// 不用 exe 的 mtime：复制、解压、杀软重写都会把它改掉，显示的就不是发版时间了。
///
/// 取本地时间（东八区）：构建脚本里没有时区数据库，直接按 UTC+8 算 ——
/// 发版机就在东八区，这样得到的正是"发版那一刻"。格式固定、不依赖系统区域设置，
/// 不会出现 `2026/10/31 下午9:56:00` 这种。
///
/// 想手动钉一个时间（比如补一个历史版本）时，构建前设 `QS_BUILD_STAMP` 即可。
fn build_stamp() -> String {
    if let Ok(s) = std::env::var("QS_BUILD_STAMP") {
        let s = s.trim().to_string();
        if !s.is_empty() {
            return s;
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // UTC+8
    let local = secs as i64 + 8 * 3600;
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant 的 civil_from_days：把"1970-01-01 起的天数"换成 (年, 月, 日)。
/// 不用第三方日期库 —— 构建脚本的依赖越少越好。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 构建期 minify：`node tools/minify-ui.js --src ui --out <dir>`。
///
/// 失败就返回 false，调用方原样内嵌 —— 构建不能因为一个可选的体积优化中断。
/// node 不在 PATH 上、脚本写坏了、磁盘满了，都走同一条降级路径。
fn try_minify(src: &Path, out: &Path) -> bool {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let res = std::process::Command::new("node")
        .arg("tools/minify-ui.js")
        .arg("--src")
        .arg(src)
        .arg("--out")
        .arg(out)
        .current_dir(manifest)
        .status();
    match res {
        Ok(s) if s.success() => true,
        Ok(s) => {
            println!("cargo:warning=前端 minify 退出码 {}，改为原样内嵌", s);
            false
        }
        Err(e) => {
            println!("cargo:warning=前端 minify 跑不起来（{}），改为原样内嵌", e);
            false
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    /* 「版本更新时间」：每次构建都算一遍当下时间并注入（见 `build_stamp`）。
     * `rerun-if-env-changed` 是为了手动指定时（QS_BUILD_STAMP）能立刻生效。 */
    println!("cargo:rerun-if-env-changed=QS_BUILD_STAMP");
    println!("cargo:rustc-env=QS_BUILD_STAMP={}", build_stamp());

    /* 版本资源**不会**跟着 Cargo.toml 自动走 —— 它是手写在 app.rc 里的。
     * v2.1.0 就踩过：程序里 `config::VERSION` 是 2.1.0，右键属性却还写着 2.0.0，
     * `OriginalFilename` 更是留着构建名 `QuickAchieve-lite.exe`（用户以为装错了）。
     * 这里在构建期对一次账，不一致就大声警告，别等发出去才发现。 */
    if let Ok(rc) = std::fs::read_to_string("app.rc") {
        let want = env!("CARGO_PKG_VERSION");
        if !rc.contains(&format!("VALUE \"FileVersion\", \"{want}\"")) {
            println!("cargo:warning=app.rc 的 FileVersion 与 Cargo.toml 的 {want} 不一致 —— 右键属性会显示旧版本号");
        }
        if !rc.contains("VALUE \"OriginalFilename\", \"QuickAchieve.exe\"") {
            println!("cargo:warning=app.rc 的 OriginalFilename 不是 QuickAchieve.exe —— 属性里会显示构建名");
        }
    }

    println!("cargo:rerun-if-changed=icons/icon.ico");
    // rc.exe 找不到（没装 Windows SDK）时不要中断构建，只是没有图标而已
    let _ = embed_resource::compile("app.rc", embed_resource::NONE);

    // ---- 前端打包 + 压缩 ----
    // 格式：magic("QSUI1") | u32 条目数 | 重复{ u16 名字长 | 名字 | u32 数据长 | 数据 }
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=tools/minify-ui.js");

    // minify 到 OUT_DIR（不动工作区的 ui/）；node 不可用就原样内嵌。
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // v3.0.5：引擎表的 .gz 改为构建期产物（见 `build_engines_gz` / `BUNDLE_EXCLUDE`）。
    build_engines_gz(&out_dir);
    let min_dir = out_dir.join("ui-min");
    let _ = std::fs::remove_dir_all(&min_dir);
    let src_base = if try_minify(&base, &min_dir) {
        min_dir.as_path()
    } else {
        base.as_path()
    };

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    walk(src_base, src_base, &mut files);
    files.sort();

    let mut raw: Vec<u8> = Vec::new();
    raw.extend_from_slice(b"QSUI1");
    raw.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (rel, abs) in &files {
        let Ok(data) = std::fs::read(abs) else { continue };
        let name = rel.as_bytes();
        raw.extend_from_slice(&(name.len() as u16).to_le_bytes());
        raw.extend_from_slice(name);
        raw.extend_from_slice(&(data.len() as u32).to_le_bytes());
        raw.extend_from_slice(&data);
    }

    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&raw).expect("压缩前端失败");
    let packed = enc.finish().expect("压缩前端失败");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ui.bundle");
    std::fs::write(&out, &packed).expect("写 ui.bundle 失败");
    println!(
        "cargo:warning=前端已内嵌：{} 个文件，{:.2} MB → 压缩后 {:.2} MB",
        files.len(),
        raw.len() as f64 / 1048576.0,
        packed.len() as f64 / 1048576.0
    );
}
