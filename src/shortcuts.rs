//! 智能直达（@go 哨兵）：只录一个链接或地址，自己判断是软件 / 网址 / 本地文件；以及快捷方式、外部软件的增删改与启动链。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`app`, `broadcast`, `redact_url`, `st`, `stash_before_restore`, `write_local_elevate_pref`

use super::*;
use crate::icon_cmds::{encode_rgba_png, fix_missing_app_exe};

/* =====================================================================
 * 智能直达（横条哨兵 @go:<id>）
 *
 * 用户口径：**只录一个链接或地址**，系统自己判断是软件、网址还是本地文件，
 * 存之前先校验能不能用，保存后能钉到横条上，点一下就打开。
 *
 * 三类目标的判据（顺序固定，先 URL 再路径）：
 *   1. `http://` / `https://` 开头，或者长得像域名（`example.com/x`）→ url
 *   2. 展开 `%VAR%` / `~` 之后**文件系统里存在**：
 *        · 目录、或扩展名不是可执行类  → file
 *        · exe / lnk / bat / cmd / msi / com / appref-ms / ps1 → app
 *   3. 没有路径分隔符的裸名字（`notepad`）→ 走 PATH 查一次，查到算 app
 *   4. 都不成立 → 报「找不到这个位置」，并提示可以直接拖文件进来
 * ===================================================================== */

/// 识别结果，直接回给设置页的添加面板。
#[derive(serde::Serialize)]
struct GoDetect {
    /// app / url / file；识别不出来时为空串
    kind: String,
    target: String,
    name: String,
    note: String,
    /// 软件类会自动抠 exe 图标，这里带一张 data URL（失败则空）
    icon: String,
    /// 默认图标类型（url / app / folder / image / video / audio / text / pdf /
    /// archive / code / doc / file）。设置页的预览卡据此画内置图 ——
    /// 否则用户还没选图标时只能看到一个字母徽标，看不出这是视频还是文档。
    #[serde(rename = "iconKind")]
    icon_kind: String,
    /// 非空 = 有问题，前端原样展示这句话
    error: String,
}

/// 用户从"复制为路径"拿到的串带引号；左右成对才剥，避免误伤文件名里的引号。
fn go_strip_quotes(s: &str) -> String {
    let t = s.trim();
    let b = t.as_bytes();
    if b.len() >= 2 {
        let (f, l) = (b[0], b[b.len() - 1]);
        if (f == b'"' && l == b'"') || (f == b'\'' && l == b'\'') {
            return t[1..t.len() - 1].trim().to_string();
        }
    }
    t.to_string()
}

/// 展开 `~` 与 `%VAR%`。**不**转成绝对路径（用户写的相对写法留着更好懂）。
fn go_expand(input: &str) -> String {
    let mut s = go_strip_quotes(input);
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Ok(home) = std::env::var("USERPROFILE") {
            s = format!("{home}{}", &s[1..]);
        }
    }
    // 最多展开 8 轮：变量值里再套变量也不会死循环
    for _ in 0..8 {
        let Some(a) = s.find('%') else { break };
        let Some(rel) = s[a + 1..].find('%') else { break };
        let b = a + 1 + rel;
        let name = &s[a + 1..b];
        if name.is_empty() {
            break;
        }
        let Ok(v) = std::env::var(name) else { break };
        s = format!("{}{}{}", &s[..a], v, &s[b + 1..]);
    }
    s
}

/// 能不能当网址。返回**规范化后**的 URL（缺协议时补 https）。
fn go_url_of(s: &str) -> Option<String> {
    let low = s.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return Some(s.to_string());
    }
    // 有空格、有反斜杠的一律不当网址（那是句子或路径）
    if s.chars().any(|c| c.is_whitespace()) || s.contains('\\') {
        return None;
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    let tld = host.rsplit('.').next().unwrap_or("");
    if host.len() < 4 || !host.contains('.') || tld.len() < 2 {
        return None;
    }
    if !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(format!("https://{s}"))
}

/// 从网址里取主机名（去掉 `www.`），用作默认名称。
fn go_host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.split(':').next().unwrap_or(host);
    host.trim_start_matches("www.").to_string()
}

fn go_is_app_ext(p: &std::path::Path) -> bool {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe" | "lnk" | "bat" | "cmd" | "com" | "msi" | "appref-ms" | "ps1"
    )
}

/// 这条入口的**图标类型**：前端据此挑一张内置图标当默认图。
///
/// 为什么不存进配置：类型是目标的属性，不是用户的设置。存进配置就有
/// "用户把 .txt 改名成 .md、图标还是旧的那张"这种陈数据；这里每次算，
/// 永远跟着实际文件走，也不用为老配置做迁移。
///
/// 分类口径（用户要求：网址、文件夹、软件、文本、图片、视频、音频各配一张图）：
///   · `app`  → 软件（有 exe 图标的仍优先用抠出来的那张）
///   · 目录   → 文件夹
///   · 其余按扩展名分到 image / video / audio / text / pdf / archive / code / doc
///   · 认不出的 → file
pub(crate) fn go_icon_kind(kind: &str, target: &str) -> &'static str {
    if kind == "url" {
        return "url";
    }
    if kind == "app" {
        return "app";
    }
    let p = std::path::PathBuf::from(go_expand(target));
    // 目录优先于扩展名：`D:////资料////v1.2` 这种带点的目录名很容易被误判成文件
    if p.is_dir() {
        return "folder";
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "heic" | "avif"
        | "tif" | "tiff" | "psd" => "image",
        /* ⚠ 这里**不能**写 `ts`：它是 TypeScript 的扩展名，而 TypeScript 文件远比
         * MPEG-TS 视频常见。以前 `ts` 同时出现在这一支和下面的 code 分支里，
         * 匹配先到先得 ⇒ **所有 .ts 文件都被当成视频**（编译器其实一直在报
         * unreachable pattern，只是被当成噪音忽略了）。 */
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
        | "rmvb" | "3gp" => "video",
        "mp3" | "wav" | "flac" | "ape" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "mid"
        | "midi" => "audio",
        "txt" | "md" | "log" | "ini" | "cfg" | "conf" | "rtf" | "csv" | "tsv" | "json"
        | "yaml" | "yml" | "toml" | "xml" => "text",
        "pdf" => "pdf",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" => "archive",
        "rs" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "py" | "java" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "go" | "php" | "rb" | "swift" | "kt" | "sh" | "ps1" | "lua"
        | "sql" | "html" | "htm" | "css" | "scss" | "vue" | "bat" | "cmd" => "code",
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "wps" | "et" | "dps" | "odt"
        | "ods" | "odp" => "doc",
        _ => "file",
    }
}

/// 网页标题：拿不到就返回 None（调用方退回主机名，绝不因此判失败）。
///
/// 3 秒硬超时 —— 添加一个入口让用户等半分钟是不可接受的；标题只是"顺手预填"，
/// 拉不到就空着让他自己写。
fn go_http_get(url: &str) -> Option<String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(2500))
        .timeout(Duration::from_secs(5))
        .build();
    /* ⚠ User-Agent / Accept 里**绝对不能有中文**。
     *
     * 这是「添加网址后不抓标题」的真正根因：老代码的 UA 结尾写的是
     * `QuickAchieve/直达` —— HTTP 头只允许 ASCII，ureq 于是在**发请求之前**
     * 就报 "invalid header value"，被 `.ok()?` 一吞，表现就是
     * "每次都抓不到、备注永远退回域名"，而日志里一个字都没有。
     * 现在:纯 ASCII 的 UA + 错误写进日志（别再静默失败）。 */
    let ua = concat!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 ",
        "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 QuickAchieve/2.6"
    );
    let resp = match agent
        .get(url)
        .set("User-Agent", ua)
        .set("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
        .set("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            win::log(&format!("go: GET {url} 失败（{e}）"));
            return None;
        }
    };
    match resp.into_string() {
        Ok(t) => Some(t),
        Err(e) => {
            win::log(&format!("go: GET {url} 读正文失败（{e}）"));
            None
        }
    }
}

/// 把 HTML 里的常见实体还原成字符（标题里 `&amp;` / `&#39;` 很常见）。
fn go_unescape(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let b = t.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(sc) = t[i..].find(';') {
                let ent = &t[i + 1..i + sc];
                let rep: Option<String> = match ent {
                    "amp" => Some("&".into()),
                    "lt" => Some("<".into()),
                    "gt" => Some(">".into()),
                    "quot" => Some("\"".into()),
                    "apos" | "#39" => Some("'".into()),
                    "nbsp" => Some(" ".into()),
                    "ldquo" => Some("“".into()),
                    "rdquo" => Some("”".into()),
                    "mdash" => Some("—".into()),
                    "middot" => Some("·".into()),
                    _ => {
                        // 数字实体：&#123; / &#x1F600;
                        let v = if let Some(h) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                            u32::from_str_radix(h, 16).ok()
                        } else if let Some(d) = ent.strip_prefix('#') {
                            d.parse::<u32>().ok()
                        } else {
                            None
                        };
                        v.and_then(char::from_u32).map(|c| c.to_string())
                    }
                };
                if let Some(rep) = rep {
                    out.push_str(&rep);
                    i += sc + 1;
                    continue;
                }
            }
        }
        // 非实体：按 UTF-8 边界推进一个字符
        let ch = t[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// 从一段 HTML 里抠 `<title>`。
fn go_title_of(body: &str) -> Option<String> {
    let low = body.to_ascii_lowercase();
    let a = low.find("<title")?;
    let open = a + low[a..].find('>')? + 1;
    let close = open + low[open..].find("</title>")?;
    let t = go_unescape(&body[open..close]);
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        None
    } else {
        Some(t.chars().take(80).collect())
    }
}

/// 页面里的"自动跳转"目标（`<meta http-equiv=refresh>` 或 `location.replace/href`）。
///
/// 为什么需要：百度首页的 **https** 版本就是个 227 字节的跳转桩
/// （`location.replace(... https→http)`），里面**没有 `<title>`** ——
/// 于是"抓标题"永远抓空、备注只能退回域名（用户报的"不会抓标题"）。
fn go_redirect_of(body: &str) -> Option<String> {
    let low = body.to_ascii_lowercase();
    // ① <meta http-equiv="refresh" content="0;url=http://...">
    if let Some(i) = low.find("http-equiv") {
        let seg = &low[i..(i + 400).min(low.len())];
        if let Some(u) = seg.find("url=") {
            let rest = &body[i + u + 4..(i + u + 4 + 500).min(body.len())];
            let end = rest
                .find(|c: char| c == '"' || c == '\'' || c == '>' || c.is_whitespace())
                .unwrap_or(rest.len());
            let cand = rest[..end].trim();
            if go_url_of(cand).is_some() {
                return Some(cand.to_string());
            }
        }
    }
    // ② location.replace("...") / location.href = "..."
    for key in ["location.replace(", "location.href", "location ="] {
        if let Some(i) = low.find(key) {
            let rest = &body[(i + key.len())..(i + key.len() + 500).min(body.len())];
            if let Some(q) = rest.find(['"', '\'']) {
                let qc = rest.as_bytes()[q] as char;
                let after = &rest[q + 1..];
                if let Some(end) = after.find(qc) {
                    let cand = after[..end].trim();
                    /* 用 go_url_of 校验：百度那种 `location.replace(location.href.replace(
                     * "https://","http://"))` 会抠出裸的 `https://`，那不是地址。 */
                    if go_url_of(cand).is_some() {
                        return Some(cand.to_string());
                    }
                }
            }
        }
    }
    None
}

/// 抓一个网址的**网页标题**（用于"添加智能直达后自动填备注"）。
///
/// 依次尝试：原地址 → 页面里的自动跳转目标（百度那种 https→http 桩）
/// → 换协议再试一次。全都拿不到才返回 None（调用方会退回域名并发一条日志）。
fn go_fetch_title(url: &str) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut cur = url.to_string();
    for _ in 0..3 {
        if seen.contains(&cur) {
            break;
        }
        seen.push(cur.clone());
        let Some(body) = go_http_get(&cur) else {
            win::log(&format!("go: 抓标题失败（连不上）{cur}"));
            break;
        };
        if let Some(t) = go_title_of(&body) {
            win::log(&format!("go: 抓到标题「{t}」← {cur}"));
            return Some(t);
        }
        if let Some(next) = go_redirect_of(&body) {
            win::log(&format!("go: 页面内跳转 {cur} → {next}，跟一次"));
            cur = next;
            continue;
        }
        // 没标题也没跳转：换个协议再试（有些站点只有 http 版本带标题）
        let alt = if cur.starts_with("https://") {
            cur.replacen("https://", "http://", 1)
        } else if cur.starts_with("http://") {
            cur.replacen("http://", "https://", 1)
        } else {
            break;
        };
        if seen.contains(&alt) {
            break;
        }
        win::log(&format!("go: {cur} 没有标题，换协议试 {alt}"));
        cur = alt;
    }
    win::log(&format!("go: 最终没抓到标题：{url}"));
    None
}

/// 从程序/快捷方式里抠一张图标（256px → 128px PNG data URL）。失败返回空串。
fn go_icon_from_exe(path: &str) -> String {
    /* ⚠ v3.0.1：这里补一次 COM 初始化。
     *
     * `extract_app_icon` 的兜底那条（`SHGetFileInfoW`）**要求调用线程先初始化 COM**
     * —— 取 `.lnk` 的图标、以及直读资源失败时都会走到它。
     * 以前 `go_detect` 只在同步命令里跑（主线程，COM 早就由 tao 初始化好了）；
     * 现在 `shortcut_detect` / `shortcut_add` / `shortcut_update` 都是 async，
     * 跑在 `t.rs` 的**工作线程**上，那几个线程没有 COM —— 不补这一句，
     * 快捷方式的图标就永远是空的。
     *
     * 已经在 STA 的线程上再调 MTA 只会返回 `RPC_E_CHANGED_MODE`（吞掉即可，公寓不变），
     * 所以对主线程无害；而"主线程在 tao 之前被改成 MTA"那种致命情况不可能发生 ——
     * 这几条命令只会在事件循环起来之后被调用（同 `win::lnk_target` 的口径）。 */
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let Some((w, h, rgba)) = win::extract_app_icon(path, 128) else {
        return String::new();
    };
    match encode_rgba_png(w, h, &rgba) {
        Some(png) => config::data_url("go.png", &png),
        None => String::new(),
    }
}

/// 识别一条输入。**只做判断和预填，不落库** —— 添加/编辑都先过它。
fn go_detect(input: &str) -> GoDetect {
    let mut d = GoDetect {
        kind: String::new(),
        target: String::new(),
        name: String::new(),
        note: String::new(),
        icon: String::new(),
        icon_kind: String::new(),
        error: String::new(),
    };
    let raw = go_strip_quotes(input);
    if raw.is_empty() {
        d.error = "先粘贴一个链接、软件路径或文件路径".into();
        return d;
    }

    // ① 网址
    if let Some(u) = go_url_of(&raw) {
        d.kind = "url".into();
        d.icon_kind = "url".into();
        d.name = go_host_of(&u);
        d.target = u.clone();
        d.note = go_fetch_title(&u).unwrap_or_else(|| d.name.clone());
        return d;
    }

    // ② / ③ 路径（含 `%VAR%` 与裸名字）
    let mut p = go_expand(&raw);
    let mut path = std::path::PathBuf::from(&p);
    if !path.exists() {
        let bare = !p.contains('\\') && !p.contains('/');
        if bare {
            match win::resolve_on_path(&p) {
                Some(found) => {
                    path = found;
                    p = path.to_string_lossy().to_string();
                }
                None => {
                    d.error = format!(
                        "找不到「{p}」。请检查路径是否写对，或者直接把程序 / 文件拖进来。"
                    );
                    return d;
                }
            }
        } else {
            d.error = format!("路径不存在：{p}。可能已被移动或删除，请重新选择。");
            return d;
        }
    }

    let is_dir = std::fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
    d.kind = if !is_dir && go_is_app_ext(&path) {
        "app".into()
    } else {
        "file".into()
    };
    d.target = p.clone();
    let fname = path
        .file_name()
        .and_then(|x| x.to_str())
        .unwrap_or(&p)
        .to_string();
    d.name = if is_dir {
        fname.clone()
    } else {
        path.file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or(&fname)
            .to_string()
    };
    // 备注：软件取程序名（stem 已经是了）、文件取文件名（带扩展名更像文件）
    d.note = if d.kind == "app" { d.name.clone() } else { fname };
    if d.kind == "app" {
        d.icon = go_icon_from_exe(&d.target);
    }
    d.icon_kind = go_icon_kind(&d.kind, &d.target).to_string();
    d
}

/// 两个目标算不算"同一个"。网址忽略大小写与结尾斜杠，路径忽略大小写。
pub(crate) fn go_same_target(a: &str, b: &str) -> bool {
    let f = |s: &str| s.trim().trim_end_matches('/').to_ascii_lowercase();
    f(a) == f(b)
}

/// 重复检查：已存在同类型同目标就返回它的名字。
fn go_dup(cfg: &Config, kind: &str, target: &str, skip: Option<&str>) -> Option<String> {
    cfg.shortcuts
        .iter()
        .find(|x| Some(x.id.as_str()) != skip && x.kind == kind && go_same_target(&x.target, target))
        .map(|x| x.name.clone())
}

/// 给设置页的"识别"按钮：把一条输入判成 app / url / file 并带回预填信息。
///
/// ⚠ v3.0.1：**必须是 async**。`go_detect` 认出网址后会去抓标题
/// （`go_fetch_title`，2.5 秒连接 / 5 秒总超时，最多试 3 轮），同步命令跑在
/// **主线程**上就是"点一下识别，整个设置页卡十几秒"。async 命令由
/// `t.rs` 丢到工作线程（见 `run_ipc` 里那段 v2.23.13 的注释）。
#[crate::t::command]
async fn shortcut_detect(input: String) -> GoDetect {
    let d = go_detect(&input);
    win::log(&format!(
        "shortcut_detect: kind={} 长度={} {}",
        if d.kind.is_empty() { "(未识别)" } else { &d.kind },
        d.target.chars().count(),
        if d.error.is_empty() { "ok" } else { "有错" }
    ));
    d
}

/// 单独抓一次网页标题。
///
/// 用在两处：
///   ① `go_detect` 里自动填备注（添加网址时用户不用手写）；
///   ② 设置页「重新抓标题」按钮 —— 改了地址、或第一次没抓到时手动重试。
///
/// ⚠ v3.0.1：`async` 的理由同上 —— 这条**本身**就是纯网络（最长十几秒）。
#[crate::t::command]
async fn url_title(url: String) -> Result<String, String> {
    let raw = go_strip_quotes(&url);
    let Some(u) = go_url_of(&raw) else {
        return Err("这不是一个网址".into());
    };
    go_fetch_title(&u).ok_or_else(|| "没抓到标题（网页没写 <title>，或者打不开）".to_string())
}

/// 保存一条直达入口。`name` / `note` / `icon` 留空就用识别结果。
///
/// ⚠ v3.0.1：`async` —— 里面先 `go_detect`（可能抓标题，十几秒），
/// 抓到之后才去拿配置锁。**锁只在后面那段**：抓标题期间不能端着配置锁，
/// 否则主线程上别的命令（读配置刷界面）会被一起卡住。
#[crate::t::command]
async fn shortcut_add(
    input: String,
    name: Option<String>,
    note: Option<String>,
    icon: Option<String>,
) -> Result<Value, String> {
    let d = go_detect(&input);
    if !d.error.is_empty() {
        return Err(d.error);
    }
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    if cfg.shortcuts.len() >= 200 {
        return Err("直达入口最多 200 条，先把用不上的删掉几条".into());
    }
    if let Some(dup) = go_dup(&cfg, &d.kind, &d.target, None) {
        return Err(format!("「{dup}」已经指向同一个目标了，不用重复添加"));
    }
    let pick = |v: Option<String>, fallback: &str| -> String {
        match v {
            Some(x) if !x.trim().is_empty() => x.trim().to_string(),
            _ => fallback.to_string(),
        }
    };
    let sc = config::Shortcut {
        id: config::new_app_id(),
        kind: d.kind.clone(),
        target: d.target.clone(),
        name: pick(name, if d.name.is_empty() { &d.target } else { &d.name }),
        note: pick(note, &d.note),
        icon: pick(icon, &d.icon),
    };
    let out = serde_json::to_value(&sc).map_err(|e| format!("序列化失败：{e}"))?;
    cfg.shortcuts.push(sc);
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    win::log("shortcut_add: 已保存 1 条直达入口");
    Ok(out)
}

/// 编辑：名称 / 备注 / 图标 / 目标都能改；改了目标会重新识别与校验。
///
/// ⚠ v3.0.1：`async` —— 改目标时要重新 `go_detect`（可能抓标题，最长十几秒）。
///
/// 顺序很关键：**先识别、后拿配置锁**。识别是纯网络，把配置锁端过这十几秒的话，
/// 主线程上任何要读配置的地方（横条刷新走 `cfg_snapshot`）都会被一起堵住 ——
/// 那就等于把"主线程卡住"换成了"配置锁卡住"，问题没解决只是换了个地方。
#[crate::t::command]
async fn shortcut_update(
    id: String,
    name: Option<String>,
    note: Option<String>,
    icon: Option<String>,
    target: Option<String>,
) -> Result<(), String> {
    /* ① 可能联网的那一段：不碰配置、不碰锁 */
    let detected = match target {
        Some(t) => {
            let d = go_detect(&t);
            if !d.error.is_empty() {
                return Err(d.error);
            }
            Some(d)
        }
        None => None,
    };
    /* ② 落库这一段：拿锁 → 复查（入口可能在这十几秒里被删了）→ 写回 */
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    let Some(pos) = cfg.shortcuts.iter().position(|x| x.id == id) else {
        return Err("这条入口已经不在了，请刷新一下".into());
    };
    // 先算新值，任何一步失败都直接返回，**不动原对象**（不留半改状态）
    let mut kind = cfg.shortcuts[pos].kind.clone();
    let mut tgt = cfg.shortcuts[pos].target.clone();
    if let Some(d) = detected {
        if let Some(dup) = go_dup(&cfg, &d.kind, &d.target, Some(&id)) {
            return Err(format!("「{dup}」已经指向同一个目标了"));
        }
        kind = d.kind;
        tgt = d.target;
    }
    let e = &mut cfg.shortcuts[pos];
    if let Some(x) = name {
        if !x.trim().is_empty() {
            e.name = x.trim().to_string();
        }
    }
    if let Some(x) = note {
        e.note = x.trim().to_string();
    }
    if let Some(x) = icon {
        e.icon = x.trim().to_string();
    }
    e.kind = kind;
    e.target = tgt;
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    Ok(())
}

/// 删除：连横条上那一格一起收掉（否则会留下点了没反应的死格子）。
#[crate::t::command]
fn shortcut_delete(id: String) -> Result<(), String> {
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    let before = cfg.shortcuts.len();
    cfg.shortcuts.retain(|x| x.id != id);
    if cfg.shortcuts.len() == before {
        return Err("这条入口已经不在了".into());
    }
    let sentinel = config::shortcut_sentinel(&id);
    cfg.bar_list.retain(|n| n != &sentinel);
    config::prune_shortcut_sentinels(&mut cfg);
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    win::log("shortcut_delete: 已删除 1 条直达入口（含横条格子）");
    Ok(())
}

/// 调整顺序：`delta = -1` 上移一位，`+1` 下移一位。到头了就原样不动。
#[crate::t::command]
fn shortcut_move(id: String, delta: i32) -> Result<(), String> {
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    let Some(pos) = cfg.shortcuts.iter().position(|x| x.id == id) else {
        return Err("这条入口已经不在了".into());
    };
    let to = pos as i32 + delta;
    if to < 0 || to as usize >= cfg.shortcuts.len() {
        return Ok(()); // 已经在头/尾，静默不动（界面上按钮本来也该灰掉）
    }
    cfg.shortcuts.swap(pos, to as usize);
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    Ok(())
}

/// 固定 / 取消固定到横条。固定的顺序就是列表顺序（追加到横条末尾）。
#[crate::t::command]
fn shortcut_pin(id: String, on: bool) -> Result<(), String> {
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    if !cfg.shortcuts.iter().any(|x| x.id == id) {
        return Err("这条入口已经不在了".into());
    }
    let sentinel = config::shortcut_sentinel(&id);
    cfg.bar_list.retain(|n| n != &sentinel);
    if on {
        cfg.bar_list.push(sentinel);
    }
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    Ok(())
}

/// 打开一条直达入口。失败一定要说清楚原因 —— 用户点一下不能"什么都没发生"。
#[crate::t::command]
fn shortcut_open(id: String) -> Result<(), String> {
    let sc = {
        let cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("内部状态异常，请重开设置页".into()),
        };
        cfg.shortcuts.iter().find(|x| x.id == id).cloned()
    };
    let Some(sc) = sc else {
        return Err("这个直达入口已经被删掉了，请刷新设置页".into());
    };
    if sc.kind == "url" {
        if !win::shell_execute_raw(&sc.target) {
            return Err(format!(
                "打不开这个网址：{}。系统里可能没有可用的浏览器。",
                sc.target
            ));
        }
        win::log("shortcut_open: 已交给系统打开网址");
        return Ok(());
    }
    let p = std::path::PathBuf::from(go_expand(&sc.target));
    if !p.exists() {
        return Err(format!(
            "路径不存在或已被移动：{}。可以点「编辑」重新指向。",
            sc.target
        ));
    }
    if !win::shell_execute_raw(&p.to_string_lossy()) {
        return Err(format!(
            "系统没能打开它：{}。可能缺少关联程序，或者它需要更高权限。",
            sc.target
        ));
    }
    win::log("shortcut_open: 已交给系统打开目标");
    Ok(())
}

/// 把图标写进某条入口：`spec` 可以是 data URL、http(s) 图片地址、本地文件路径。
#[crate::t::command]
async fn shortcut_set_icon(id: String, spec: String) -> Result<String, String> {
    let spec = spec.trim().to_string();
    if spec.is_empty() {
        return Err("图标地址是空的".into());
    }
    let url = if spec.starts_with("data:image/") {
        if spec.len() > 3 * 1024 * 1024 {
            return Err("这张图太大了（超过 3MB），换一张小一点的".into());
        }
        spec
    } else if spec.starts_with("http://") || spec.starts_with("https://") {
        // 图片地址：下载下来转成 data URL 存进配置 ——
        // 存网址而不是存图，用户一断网横条上就是个破图；存图没有这个隐患。
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(3000))
            .timeout(Duration::from_secs(8))
            .build();
        let resp = agent
            .get(&spec)
            .set("User-Agent", "Mozilla/5.0 QuickAchieve")
            .call()
            .map_err(|e| format!("下载这个图片失败：{e}"))?;
        let ctype = resp.header("content-type").unwrap_or("").to_ascii_lowercase();
        use std::io::Read as _;
        let mut buf: Vec<u8> = Vec::new();
        resp.into_reader()
            .take(3 * 1024 * 1024 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("读取图片数据失败：{e}"))?;
        if buf.len() > 3 * 1024 * 1024 {
            return Err("这个图片超过 3MB，换一张小一点的".into());
        }
        let ext = if ctype.contains("svg") {
            "svg"
        } else if ctype.contains("webp") {
            "webp"
        } else if ctype.contains("gif") {
            "gif"
        } else if ctype.contains("bmp") {
            "bmp"
        } else if ctype.contains("icon") {
            "ico"
        } else if ctype.contains("jpeg") || ctype.contains("jpg") {
            "jpg"
        } else {
            "png"
        };
        config::data_url(&format!("go.{ext}"), &buf)
    } else {
        let p = std::path::PathBuf::from(go_expand(&spec));
        if !p.is_file() {
            return Err(format!("找不到这个图片文件：{}", spec));
        }
        let bytes = std::fs::read(&p).map_err(|e| format!("读不出这个图片：{e}"))?;
        if bytes.len() > 3 * 1024 * 1024 {
            return Err("这张图超过 3MB，换一张小一点的".into());
        }
        let fname = p.file_name().and_then(|x| x.to_str()).unwrap_or("go.png");
        config::data_url(fname, &bytes)
    };

    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return Err("内部状态异常，请重开设置页".into()),
    };
    let Some(pos) = cfg.shortcuts.iter().position(|x| x.id == id) else {
        return Err("这条入口已经不在了".into());
    };
    cfg.shortcuts[pos].icon = url.clone();
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    Ok(url)
}

/// 用文件对话框挑一张本地图片当图标（挑完直接落库，返回 data URL）。
#[crate::t::command]
async fn shortcut_pick_icon(id: String, app: AppHandle) -> Result<String, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("给这个直达入口挑一张图标")
            .add_filter("图片", &["svg", "png", "jpg", "jpeg", "ico", "webp", "gif", "bmp"])
            .pick_file();
        let _ = tx.send(picked);
    });
    let picked = rx
        .recv_timeout(Duration::from_secs(180))
        .map_err(|_| "选择图标超时了，请重试".to_string())?;
    let Some(path) = picked else {
        return Err("已取消".into());
    };
    shortcut_set_icon(id, path.to_string_lossy().to_string()).await
}

/// `add_app_impl_full` 的**不带启动参数 / 不提权**的薄包装。
///
/// v3.0.3：生产路径早就全走 `add_app_impl_full` 了（`add_app` 命令要收
/// args / admin），这个包装**只剩单测在用** —— 标 `#[cfg(test)]` 让它不再
/// 在正式构建里报 `never used`（CI 的 clippy 门槛是 `-D warnings`），
/// 测试覆盖一点不少。
#[cfg(test)]
pub(crate) fn add_app_impl(cfg: &mut Config, name: &str, url: &str, kind: &str) -> Result<String, String> {
    add_app_impl_full(cfg, name, url, kind, "", false)
}

pub(crate) fn add_app_impl_full(
    cfg: &mut Config,
    name: &str,
    url: &str,
    kind: &str,
    args: &str,
    admin: bool,
) -> Result<String, String> {
    if cfg.apps.len() >= 60 {
        return Err("外部软件最多 60 个".into());
    }
    let mut e = config::clean_app_full(cfg, name, url, kind, args, admin, None)?;
    e.id = config::new_app_id();
    let id = e.id.clone();
    cfg.apps.push(e);
    cfg.bar_list.push(config::app_sentinel(&id));
    Ok(id)
}

#[crate::t::command]
fn add_app(
    name: String,
    url: String,
    kind: String,
    args: Option<String>,
    admin: Option<bool>,
) -> Result<String, String> {
    let id = {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("内部状态异常".into()),
        };
        let id = add_app_impl_full(
            &mut cfg,
            &name,
            &url,
            &kind,
            args.as_deref().unwrap_or(""),
            admin.unwrap_or(false),
        )?;
        config::save_deferred(&cfg);
        id
    };
    broadcast();
    Ok(id)
}

/// 改名字 / 改地址的业务本体。横条哨兵按 **id** 钉，改名不影响那一格。
///
/// v3.0.3：同 [`add_app_impl`] —— 生产走 `update_app_impl_full`，
/// 这个包装只剩单测在用，标 `#[cfg(test)]`。
#[cfg(test)]
pub(crate) fn update_app_impl(
    cfg: &mut Config,
    id: &str,
    name: &str,
    url: &str,
    kind: &str,
) -> Result<(), String> {
    update_app_impl_full(cfg, id, name, url, kind, "", false)
}

fn update_app_impl_full(
    cfg: &mut Config,
    id: &str,
    name: &str,
    url: &str,
    kind: &str,
    args: &str,
    admin: bool,
) -> Result<(), String> {
    let Some(pos) = cfg.apps.iter().position(|a| a.id == id) else {
        return Err("这个软件已经不在了".into());
    };
    // 校验时把自己摘出来（重名检查跳过自己），但 apps 还是完整的 ——
    // clean_app_full 只读 cfg.apps 做判重，不影响别的。
    let mut e = config::clean_app_full(cfg, name, url, kind, args, admin, Some(id))?;
    // ⚠ clean_app 不管 id（新建时由调用方用 new_app_id 现生成）—— 编辑必须
    // 把原 id 还回去。直接整体覆盖会把 id 抹成空串，横条上那颗按 id 钉的
    // 格子当场变孤儿：点下去「这个软件已经不在了」，设置页里也再也删不掉它。
    e.id = id.to_string();
    cfg.apps[pos] = e;
    Ok(())
}

#[crate::t::command]
fn update_app(
    id: String,
    name: String,
    url: String,
    kind: String,
    args: Option<String>,
    admin: Option<bool>,
) -> Result<(), String> {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("内部状态异常".into()),
        };
        update_app_impl_full(
            &mut cfg,
            &id,
            &name,
            &url,
            &kind,
            args.as_deref().unwrap_or(""),
            admin.unwrap_or(false),
        )?;
        config::save_deferred(&cfg);
    }
    broadcast();
    Ok(())
}

/// 删除外部软件的业务本体：**软件 + 横条哨兵 + 自定义图标**三样一起清。
///
/// 留着哨兵不管的话，横条上会多出一格「点不动的幽灵图标」；
/// 留着 overrides 不管的话，icons 目录里会堆一个谁都不引用的孤儿文件。
pub(crate) fn remove_app_impl(cfg: &mut Config, id: &str) -> bool {
    let Some(pos) = cfg.apps.iter().position(|a| a.id == id) else {
        return false;
    };
    cfg.apps.remove(pos);
    cfg.bar_list.retain(|n| n != &config::app_sentinel(id));
    if let Some(f) = cfg.overrides.remove(&config::app_sentinel(id)) {
        config::drop_icon(&f);
    }
    true
}

#[crate::t::command]
fn remove_app(id: String) {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        remove_app_impl(&mut cfg, &id);
        config::save_deferred(&cfg);
    }
    broadcast();
}

/// 把地址交给系统打开。`file://` 先转成本地路径再喂 ShellExecute ——
/// 直接递 URI 给 ShellExecuteW 在部分 Windows 版本上会静默失败（它更认原生路径）。
///
/// ⚠ 走 `that_detached`（起独立进程后立刻返回）而不是 `that`：本函数唯一的调用方
///   是**同步命令** `open_app`，它跑在主线程上。用阻塞版的话，用户的观感就是
///   「点了软件图标，横条要等浏览器/资源管理器拉起来才肯收」—— 机器慢时能卡好几秒，
///   期间右键菜单、托盘都点不动（和 `open_url_in_browser` 是同一个坑）。
fn shell_open(url: &str) -> Result<(), String> {
    let target = if let Some(rest) = url.strip_prefix("file://") {
        if let Some(unc) = rest.strip_prefix("//") {
            // file://server/share/x → \\server\share\x
            format!("\\\\{}", unc.replace('/', "\\"))
        } else {
            // file:///C:/x → /C:/x → C:\x
            let p = rest.trim_start_matches('/');
            p.replace('/', "\\")
        }
    } else {
        url.to_string()
    };
    // 本地路径先自己探一下。open crate 在 Windows 上可能经由 PowerShell 启动器，
    // 它的 io::Error 会把**整段脚本文本**带回来 —— 原样显示在横条上就是一大坨
    // 英文（探针实测 400+ 字符）。不存在的文件/程序自己就能判断，给一句人话。
    if looks_like_local_path(&target) && !std::path::Path::new(&target).exists() {
        return Err(format!("找不到 {target}，去设置里检查一下地址"));
    }
    open::that_detached(&target).map_err(|e| {
        // 别的失败原因同样只取第一行、截到 80 字符：横条提示位很窄，
        // 用户需要知道的是"系统拒绝了"，不是启动器的内部细节。
        let first = e.to_string().lines().next().unwrap_or("").trim().to_string();
        let brief: String = first.chars().take(80).collect();
        format!("系统打不开这个地址（{brief}）")
    })
}

/// 像不像一个本机路径（盘符 `C:\…` 或 UNC `\\srv\…`）—— 只对这类做存在性预检，
/// 网页 / 协议链接不归它管。
fn looks_like_local_path(target: &str) -> bool {
    let b = target.as_bytes();
    b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic()
        || target.starts_with("\\\\")
}

/// 「软件直达」本地唤起链（#154）。
///
/// 依次尝试 `entry.app` 里的每一项，任一项成功即返回 true：
///   ① 带 `://` 的 → URI 协议（`weixin://` / `dingtalk://…`），裸
///      ShellExecuteW 直抒。协议里可以直接带页面地址（钉钉的
///      `…/page/link?url=` 就是在客户端内开指定页），所以"启动软件
///      + 打开指定页面"是一步完成的。
///   ② 其余 → 开始菜单 `.lnk` 按名字精确匹配启动。
///
/// 全部失败返回 false，调用方回落到网页 `url` —— 没装这个软件的机器上
/// 行为与改动前完全一致（这正是这条链要的"零回归"）。
/// 从唤起目标里取 URI 协议名（scheme）：`"weixin://"` → `Some("weixin")`；
/// 开始菜单名（不含 `://`）→ `None`。
/// 只放行 `[A-Za-z0-9.+-]` 组成的scheme（RFC 3986 的合法集），
/// 顺带挡住把奇怪字符串当协议名送进注册表查询的可能。
pub(crate) fn scheme_of(target: &str) -> Option<&str> {
    let i = target.find("://")?;
    let s = &target[..i];
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+')
    {
        return None;
    }
    Some(s)
}

/// 软件直达的本地唤起链（#154）：按 app 数组顺序依次尝试，
/// 任一环成功即返回 true（调用方据此决定不回落网页）。
///
/// 协议环**必须先查注册表**（`protocol_registered`）：未注册协议的
/// ShellExecuteW 返回值是 42（假成功，见 win.rs 里那段 ⚠ 实测记录），
/// 不预检就会在没装该软件的机器上"唤起成功"却不发生任何事，
/// 连网页兜底都不走 —— 比改动前更糟。
pub(crate) fn launch_app_chain(entry: &engines::EngineEntry) -> bool {
    for target in &entry.app {
        if let Some(scheme) = scheme_of(target) {
            if !win::protocol_registered(scheme) {
                win::log(&format!("appchain: 协议未注册 {scheme}://，试下一项"));
                continue;
            }
            if win::shell_execute_raw(target) {
                win::log(&format!("appchain: 协议唤起成功 {target}"));
                return true;
            }
            win::log(&format!("appchain: 协议唤起失败 {target}，试下一项"));
        } else if win::launch_start_menu(target) {
            win::log(&format!("appchain: 开始菜单唤起成功「{target}」"));
            return true;
        }
    }
    false
}

/// 给 Windows 命令行里的一个值加引号。
///
/// 只在必要时包裹（空串 / 含空白 / 含双引号），内部的双引号按
/// CommandLineToArgvW 的规则转义：n 个反斜杠 + 引号要写成 2n+1 个
/// 反斜杠 + 引号；结尾的 n 个反斜杠要写成 2n 个再收引号。
pub(crate) fn quote_app_arg(s: &str) -> String {
    let need = s.is_empty() || s.chars().any(|c| c.is_whitespace() || c == '"');
    if !need {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut bs = 0usize;
    for ch in s.chars() {
        if ch == '\\' {
            bs += 1;
            continue;
        }
        if ch == '"' {
            for _ in 0..(bs * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            bs = 0;
        } else {
            for _ in 0..bs {
                out.push('\\');
            }
            out.push(ch);
            bs = 0;
        }
    }
    for _ in 0..(bs * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// 把搜索词填进本机程序的启动参数模板。%s 与 {query} 等价，
/// 都替换成已加引号的一个参数（欧路词典：-w {query}）。
///
/// 用户可能自己给占位符加了引号（`-w "%s"`）—— 先认带引号的形式，
/// 免得替换完变成 `-w ""hello world""`。单趟扫描：替换进去的查询词
/// 里就算带着 %s / {query}，也不会被二次展开。
pub(crate) fn fill_app_args(template: &str, query: &str) -> String {
    let quoted = quote_app_arg(query);
    let mut out = String::with_capacity(template.len() + quoted.len());
    let mut rest = template;
    while let Some(ch) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("\"%s\"") {
            out.push_str(&quoted);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("\"{query}\"") {
            out.push_str(&quoted);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("%s") {
            out.push_str(&quoted);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("{query}") {
            out.push_str(&quoted);
            rest = r;
        } else {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

/// 点横条上外部软件那一格。
///
/// 打开类（#135 之前这就是全部行为）：原样打开地址（网页 / 协议链接 /
/// 本机程序）—— 不取选区、不拼查询词、不碰剪贴板，就是一次纯粹的「打开」。
///
/// 搜索类（#135 新增，url 带 %s、args 带 %s 或 {query}，或 kind 显式为
/// search）：和 open_search 同一个口径 —— 拿选中文字替换占位符。text 是
/// 前端传来的当前选区，没传 / 空的用后端存的选区兜底（同款 fallback）；
/// 还是没有就报错，让前端提示「先选中文字」。
///
/// 本机程序（C:/… 或 file:///…）走 ShellExecuteW + 启动参数，可带
/// admin=true 提权；网页 / 协议链接仍走 shell_open，参数必须为空。
#[crate::t::command]
pub(crate) fn open_app(id: String, text: Option<String>) -> Result<(), String> {
    let (url, kind, args, admin) = {
        let cfg = match st().cfg.lock() {
            Ok(c) => c.clone(),
            Err(_) => return Err("内部状态异常".into()),
        };
        match cfg.apps.iter().find(|a| a.id == id) {
            Some(a) => (
                a.url.clone(),
                config::app_kind_full(&a.url, &a.kind, &a.args),
                a.args.clone(),
                a.admin,
            ),
            None => return Err("这个软件已经不在了".into()),
        }
    };
    let local = config::app_local_path(&url);

    /* v2.23.129：路径不在盘上 —— 内置引擎（以及用户改过路径的软件）最常见的情况。
     * 交给 fix_missing_app_exe 问一句再让他选，别丢一个 "找不到这个程序" 了事。 */
    if let Some(path) = local.as_deref() {
        if !std::path::Path::new(path).is_file() {
            return fix_missing_app_exe(id, text);
        }
    }

    if kind == "search" {
        let query = match text.filter(|t| !t.trim().is_empty()) {
            Some(t) => t,
            None => st().sel.lock().map(|s| s.clone()).unwrap_or_default(),
        };
        if query.trim().is_empty() {
            return Err("先选中文字，再点这个搜索".into());
        }
        if let Some(path) = local.as_deref() {
            if !config::has_query_slot(&args) {
                return Err("这个软件的启动参数里没有 %s / {query}，去设置里补上".into());
            }
            let filled = fill_app_args(&args, &query);
            win::log(&format!("open_app: {id} 本机搜索 -> {path}"));
            win::launch_app_args(path, &filled, admin)?;
            dismiss_bar();
            return Ok(());
        }
        let url = url.replace("%s", &engines::encode_query(&query));
        win::log(&format!(
            "open_app: {id} 搜索类 -> {}",
            url.chars().take(180).collect::<String>()
        ));
        // 替换后再校验一次：%s 里可能被塞进奇怪的东西（理论上前端已编码）
        if let Err(e) = config::validate_app_url(&url) {
            win::log(&format!("open_app: 搜索类地址不合法，拒绝打开（{e}）"));
            return Err("这个地址不合法，去设置里改一下".into());
        }
        shell_open(&url)?;
        dismiss_bar();
        return Ok(());
    }

    if let Some(path) = local.as_deref() {
        win::log(&format!("open_app: {id} 本机打开 -> {path}"));
        win::launch_app_args(path, &args, admin)?;
        dismiss_bar();
        return Ok(());
    }

    win::log(&format!("open_app: {id} -> {}", redact_url(&url)));
    // 打开前再校验一次：配置可能是旧版本留下来的、或用户手改过 config.json
    if let Err(e) = config::validate_app_url(&url) {
        win::log(&format!("open_app: 地址不合法，拒绝打开（{e}）"));
        return Err("这个地址不合法，去设置里改一下".into());
    }
    shell_open(&url)?;
    dismiss_bar();
    Ok(())
}

#[crate::t::command]
fn reset_all() {
    /* ⚠ v2.23.18：这是**唯一一个一键毁掉用户数据的按钮**（设置页「恢复全部默认」），
     * 以前它做了三件不可逆的事，而且没有二次确认：
     *
     *   ① `*cfg = Config::default()` → 备份密码变空串 →
     *      `save` 里 `stash_backup_password("")` 会把 `backup.key` **删掉** ——
     *      那份钥匙是解开所有加密备份的唯一凭据，删了之后本机再也打不开任何一个
     *      旧备份（用户手里有文件也没用）。
     *   ② `config::drop_icon()` 把 icons 目录里用户自己的图标**真删了**，
     *      而滚动备份只存文件名、不存字节 → 图标永久丢失。
     *   ③ 没有留任何快照，点错了没有退路。
     *
     * 现在的口径：**重置设置，但不销毁凭据和素材**。
     *   · 先按惯例留一份 `before-restore` 快照（点错了能退回来）；
     *   · 保留备份密码（`backup_password` / `backup.key`）—— 那不是"设置"，
     *     是解开历史备份的钥匙；
     *   · 保留启动密码（`startup_password_hash`，v3.0.1 补）—— 那是安全锁，
     *     一次"恢复默认"不该顺手把它解除；
     *   · 图标文件**不删**（只是配置里不再引用它们，留在盘上没有坏处）。 */
    stash_before_restore("恢复全部默认");
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        /* 这两样**不属于"设置"**，重置时原样带过去：
         *   · `backup_password` 是解开历史备份的钥匙（丢了等于本机所有旧备份作废，
         *     见上面 ①）；
         *   · `startup_password_hash` 是启动密码（启动时要输入的那把锁）。
         *     它被清空的话，一次"恢复默认"就把用户自己设的口令**默默解除了** ——
         *     这在共享电脑上是最糟的后果，而用户点这个按钮时想的是"把界面调回原样"。
         *     要清口令就回设置页关一次，那是个明确的动作。 */
        let keep_pw = cfg.backup_password.clone();
        let keep_lock = cfg.startup_password_hash.clone();
        *cfg = Config::default();
        cfg.backup_password = keep_pw;
        cfg.startup_password_hash = keep_lock;
        config::save_deferred(&cfg);
    }
    /* v3.0.1：**开机自启 / 提权偏好也要跟着关掉**。
     *
     * 它们描述的是"这台机器的真实状态"（HKCU 的 Run 项、`elevate.pref` 文件），
     * 不只是配置里的两个 bool。只重置配置的话，机器上的 Run 项还在 →
     * 设置里显示"关"、实际每次开机照样自启，而且再没有代码去清它
     * （和 `restore_from_text` 漏那一步是同一个坑，那边已修）。
     * `Config::default()` 的两项都是关，所以这里直接传 false。 */
    crate::autostart::apply(false, false);
    write_local_elevate_pref(false);
    broadcast();
    win::log(
        "reset_all: 已恢复默认设置（备份密码、启动密码与图标文件保留，已关闭开机自启，并留了恢复前快照）",
    );
}

