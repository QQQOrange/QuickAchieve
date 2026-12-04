//! 图片类工具命令：设置页独立抠图、抠图结果导出、应用选择器、横条引擎开关。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`APP`, `app`, `bar_hwnd`, `broadcast`, `close_window`, `st`, `wv_args`

use super::*;
use crate::icon_cmds::{icon_ext_from_mime};

/* ══ r80g：设置页里的独立抠图工具 ══
 *
 * 用户原话：「设置通用 ai 抠图这一框最好也有一个抠图按钮，那这样我也可以用这个
 * 软件来实现抠图，搜完我就直接自己自定义地方保存」。
 *
 * 所以这里有两条命令：
 *   · `ai_cutout_pick`  —— 选一张图进来抠（返回抠好的 data URL 给界面预览）
 *   · `ai_cutout_save`  —— 把抠好的结果另存到用户选的位置
 *
 * 与图标编辑器那条链路的区别：那里是"给图标抠背景"，要写 overrideIcons、
 * 要跟横条联动；这里是**单纯的图片工具** —— 输入一张图、输出一张图，
 * 不碰任何配置。所以单独一套，不硬塞进 iconedit 的会话机制里。 */

/// 挑一张图并抠图，返回 `{"src": "<dataUrl>", "removed": N, "noBackground": bool, "elapsedMs": M}`。
///
/// 用 `params` 让界面能复用同一套 AI 参数；`modelId` 允许界面**临时换模型**
/// （用户要求「如果某一个我抠的不满意，我能立刻换另一个来抠」）。
#[crate::t::command]
fn ai_cutout_pick(
    app: AppHandle,
    params: Option<aimatte::Params>,
    model_id: Option<String>,
) -> Result<Value, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("挑一张图来抠")
            .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "ico"])
            .pick_file();
        let _ = tx.send(picked);
    });
    let picked = match rx.recv_timeout(std::time::Duration::from_secs(180)) {
        Ok(p) => p,
        Err(_) => return Err("选图超时".to_string()),
    };
    let Some(path) = picked else {
        return Ok(json!({ "cancel": true }));
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("读图失败：{e}"))?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err("这张图超过 32MB，换一张小一点的".to_string());
    }
    let p = params.unwrap_or_default();
    let t0 = std::time::Instant::now();
    let (png, removed, no_bg) = iconedit::remove_background_ex(&bytes, None, &p, model_id.as_deref())?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("cutout.png")
        .to_string();
    win::log(&format!(
        "ai_cutout_pick: {} 抠掉 {removed} 用时 {}ms",
        path.display(),
        t0.elapsed().as_millis()
    ));
    Ok(json!({
        // 用原名做 data URL 的"文件名"（前端另存时作为默认文件名）
        "src": config::data_url(&name, &png),
        "removed": removed,
        "noBackground": no_bg,
        "elapsedMs": t0.elapsed().as_millis() as u64,
        "name": name,
    }))
}

/// 把抠好的图另存到用户选的位置（`ai_cutout_pick` 的结果）。
///
/// `suggested`：默认文件名（一般是原图名加 `-抠图`）。
#[crate::t::command]
fn ai_cutout_save(
    app: AppHandle,
    src: String,
    suggested: Option<String>,
) -> Result<Value, String> {
    let (_mime, bytes) = read_icon_src(&src)?;
    let name = suggested
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "cutout.png".to_string());
    // 文件名安全化（同 icon_editor_export 的口径）
    let safe: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' || c == '.' { c } else { '_' })
        .collect();
    let safe = safe.trim_matches(|c| c == '.' || c == ' ').to_string();
    let safe = if safe.is_empty() { "cutout.png".to_string() } else { safe };
    // 统一存成 PNG（抠图结果恒带 alpha，jpg 存不了透明）
    let stem = safe.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(safe.clone());
    let default_name = format!("{stem}.png");

    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let dlg_name = default_name.clone();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("保存抠好的图")
            .set_file_name(&dlg_name)
            .add_filter("PNG（保留透明）", &["png"])
            .add_filter("所有文件", &["*"])
            .save_file();
        let _ = tx.send(picked);
    });
    let picked = match rx.recv_timeout(std::time::Duration::from_secs(180)) {
        Ok(p) => p,
        Err(_) => return Err("保存对话框超时".to_string()),
    };
    let Some(path) = picked else {
        return Ok(json!({ "cancel": true }));
    };
    std::fs::write(&path, &bytes).map_err(|e| format!("写文件失败：{e}"))?;
    win::log(&format!("ai_cutout_save: {} 字节 -> {}", bytes.len(), path.display()));
    Ok(json!({ "ok": true, "path": path.to_string_lossy(), "bytes": bytes.len() }))
}

/// **导出处理结果到用户选定的文件**（「导出」按钮）。
///
/// 与 `icon_editor_save` 的区别：
///   · `save` 是**应用**到横条（写 icons 目录 + overrideIcons + 广播）；
///   · `export` 是**另存为一份文件**，不改任何配置、不动横条图标 ——
///     用户想把抠好的图标拿到别处用（发出去、存进素材库、放到别的软件里）。
///
/// 为什么走主线程弹窗：`rfd` 的对话框要自己抽消息，从 Tauri 命令线程直接调
/// 会把窗口一起拖死（项目里 8448 / 8527 行有同样的注释与教训）。
///
/// 返回：
///   · `{"ok":true,"path":"...","bytes":N}` 导出成功
///   · `{"ok":false,"cancel":true}` 用户取消（**不是错误**，前端不该报红）
///   · `Err(...)` 真失败（写不进去 / 图读不出来）
#[crate::t::command]
fn icon_editor_export(app: AppHandle, src: String, suggested: Option<String>) -> Result<Value, String> {
    let (mime, bytes) = read_icon_src(&src)?;
    let ext = icon_ext_from_mime(&mime);
    // 默认文件名：优先用调用方给的（一般是图标名），否则用会话键，再不行用个通用名。
    // 都要走一遍安全化 —— 引擎名里可能有 `（首页）`、`/`、`:` 之类不能做文件名的字符。
    let raw_name = suggested
        .filter(|s| !s.trim().is_empty())
        .or_else(|| iconedit::load_session().map(|s| s.name))
        .unwrap_or_else(|| "icon".to_string());
    let safe: String = raw_name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    // 去掉首尾的点和空格（Windows 不允许文件名以点/空格结尾），再兜个底
    let safe = safe.trim_matches(|c| c == '.' || c == ' ').to_string();
    let safe = if safe.is_empty() { "icon".to_string() } else { safe };
    let default_name = format!("{safe}.{ext}");

    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let dlg_name = default_name.clone();
    let dlg_ext = ext.to_string();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("导出图标")
            .set_file_name(&dlg_name)
            .add_filter(dlg_ext.to_uppercase(), &[dlg_ext.as_str()])
            .add_filter("所有文件", &["*"])
            .save_file();
        let _ = tx.send(picked);
    });
    let picked = match rx.recv_timeout(std::time::Duration::from_secs(180)) {
        Ok(p) => p,
        Err(_) => return Err("导出对话框超时未响应".to_string()),
    };
    let Some(path) = picked else {
        // 用户取消 —— 不是错误
        return Ok(json!({ "ok": false, "cancel": true }));
    };

    std::fs::write(&path, &bytes).map_err(|e| format!("写文件失败：{e}"))?;
    win::log(&format!(
        "icon_editor_export: {} 字节 -> {}",
        bytes.len(),
        path.display()
    ));
    Ok(json!({
        "ok": true,
        "path": path.to_string_lossy(),
        "bytes": bytes.len(),
    }))
}

/// 把图标 src 读成 `(mime, 字节)`。只认 data URL（base64）—— 编辑器链路里
/// 所有 src 都是 data URL：挑的图、overrideIcons、dirIcons 本来就是，
/// 内置 iconFile 由设置页 fetch 成 data URL 再传进来。
pub(crate) fn read_icon_src(src: &str) -> Result<(String, Vec<u8>), String> {
    let s = src.trim();
    let Some(rest) = s.strip_prefix("data:") else {
        return Err("图片格式不对（只支持 data URL）".to_string());
    };
    let Some(comma) = rest.find(',') else {
        return Err("data URL 格式不对".to_string());
    };
    let mime = rest[..comma].to_string();
    let body = rest[comma + 1..].trim();
    // base64 标记在 mime 段里（`data:image/png;base64,<数据>`），不在 body
    let bytes = if mime.contains("base64") {
        config::base64_decode(body)
    } else {
        // 少数手写 data URL 是 percent-encoded（SVG 常见）
        percent_decode(body)
    };
    if bytes.is_empty() {
        return Err("图片内容是空的".to_string());
    }
    Ok((mime, bytes))
}

/// data URL 的 percent-encoded 形式解码（`%E4%B8%AD` → 字节）。
pub(crate) fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[crate::t::command]
fn reset_icon(engine: String) {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        if let Some(old) = cfg.overrides.remove(&engine) {
            config::drop_icon(&old);
        }
        config::save_deferred(&cfg);
    }
    broadcast();
    let _ = app().emit_to("settings", "qs://toast", "已恢复内置图标");
}

/// 黑白名单拾取器：把「鼠标下面那个窗口」所属的程序名报回来。
///
/// 坐标由 picker.html 给 —— 那是一张铺满全屏、十字光标的透明窗口，点哪就传哪。
/// 这里一进来就先把它关掉：它铺满全屏，留着会挡住用户继续操作。
/// 取窗口时走 `win::foreign_window_at`，会沿 Z 序跳过我们自己所有窗口，
/// 所以不依赖「关窗」这一步是否已经生效（关窗是异步的，时机不好把握）。
#[crate::t::command]
fn pick_app_at(x: f64, y: f64, dpr: f64) -> Result<String, String> {
    if !x.is_finite() || !y.is_finite() {
        close_window("picker");
        return Err("坐标不对".into());
    }
    let d = if dpr.is_finite() && dpr > 0.0 { dpr } else { 1.0 };
    // CSS 坐标 → 物理坐标：窗口铺在虚拟屏原点上，多显示器时 vx/vy 可能是负的
    let (vx, vy, _, _) = win::virtual_screen();
    let px = vx + (x * d).round() as i32;
    let py = vy + (y * d).round() as i32;

    close_window("picker");
    std::thread::sleep(Duration::from_millis(60));

    /* 取点要稳一点：用户可能正好点在两个窗口的缝、或者点到一块桌面上。
     * 先试精确位置，取不到就在附近 3×3 的一小圈里挪着试 —— 因为 60ms 之后
     * 覆盖层刚消失，稍微偏一点往往就能落到目标程序身上。 */
    let try_points = [
        (px, py),
        (px + 6, py), (px - 6, py), (px, py + 6), (px, py - 6),
        (px + 10, py + 10), (px - 10, py - 10), (px + 10, py - 10), (px - 10, py + 10),
    ];
    let mut exe: Option<String> = None;
    for (i, (tx, ty)) in try_points.iter().enumerate() {
        let hwnd = win::foreign_window_at(*tx, *ty);
        if let Some(e) = win::process_exe(win::window_pid(hwnd)) {
            if !e.is_empty() {
                if i > 0 {
                    win::log(&format!("pick_app_at: 精确点没取到，退到 ({tx},{ty}) 命中 {e}"));
                }
                exe = Some(e);
                break;
            }
        }
    }

    match exe {
        Some(e) => {
            win::log(&format!("pick_app_at: ({px},{py}) -> {e}"));
            // 顺手也推给设置面板一份，前端不用再绕一圈
            let _ = APP.get().map(|a| a.emit_to("settings", "qs://picked-app", e.clone()));
            Ok(e)
        }
        None => {
            win::log(&format!("pick_app_at: ({px},{py}) 附近都没取到进程名"));
            // 重要消息要让用户看见：别让面板在后台默默失败
            let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", "没认出这个位置是哪个程序，换个窗口中心再点一次"));
            Err("没认出这个位置是哪个程序，换个地方再点一次".into())
        }
    }
}

/// r59：和 [`pick_app_at`] 同一套点选，但回的是**完整路径**而不是程序名。
///
/// 为什么要多这一条：`pick_app_at` 给"黑白名单"用，那边只认 `notepad.exe`
/// 这种短名；而「快捷键引擎 → 绑定应用」要把路径存进配置、以后靠它拉起程序，
/// 只给短名的话 `launch_app` 找不到东西。
///
/// 逻辑照抄 `pick_app_at`（同样 3×3 退让、同样跳过我们自己的窗口），
/// 只把最后取名的 `process_exe` 换成 `process_exe_path`。
#[crate::t::command]
fn pick_app_path_at(x: f64, y: f64, dpr: f64) -> Result<String, String> {
    if !x.is_finite() || !y.is_finite() {
        close_window("picker");
        return Err("坐标不对".into());
    }
    let d = if dpr.is_finite() && dpr > 0.0 { dpr } else { 1.0 };
    let (vx, vy, _, _) = win::virtual_screen();
    let px = vx + (x * d).round() as i32;
    let py = vy + (y * d).round() as i32;

    close_window("picker");
    std::thread::sleep(Duration::from_millis(60));

    let try_points = [
        (px, py),
        (px + 6, py), (px - 6, py), (px, py + 6), (px, py - 6),
        (px + 10, py + 10), (px - 10, py - 10), (px + 10, py - 10), (px - 10, py + 10),
    ];
    let mut path: Option<String> = None;
    for (i, (tx, ty)) in try_points.iter().enumerate() {
        let hwnd = win::foreign_window_at(*tx, *ty);
        let pid = win::window_pid(hwnd);
        if pid == std::process::id() {
            continue;   // 点到自己了，跳过
        }
        if let Some(p) = win::process_exe_path(pid) {
            if !p.is_empty() {
                if i > 0 {
                    win::log(&format!("pick_app_path_at: 精确点没取到，退到 ({tx},{ty}) 命中 {p}"));
                }
                path = Some(p);
                break;
            }
        }
    }

    match path {
        Some(p) => {
            win::log(&format!("pick_app_path_at: ({px},{py}) -> {p}"));
            let _ = APP.get().map(|a| a.emit_to("settings", "qs://picked-app-path", p.clone()));
            Ok(p)
        }
        None => {
            win::log(&format!("pick_app_path_at: ({px},{py}) 附近都没取到程序路径"));
            let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", "没认出这个位置是哪个程序，换个窗口中心再点一次"));
            Err("没认出这个位置是哪个程序，换个地方再点一次".into())
        }
    }
}

/// 打开「拾取程序」的透明覆盖层（十字光标，点哪个窗口就收哪个程序）。
///
/// ⚠ 建窗必须**脱开当前命令调用栈**（`spawn` 一个线程去做）。
/// 配置面板点那颗按钮时，命令是在 Tauri 的异步运行时里跑的、这次调用还没返回；
/// 如果就地 `run_on_main_thread` 去 `WebviewWindowBuilder::build()`，主线程会在
/// 建 WebView2 的过程中回头等这把还没释放的锁 —— 直接死锁，表现为"点了没反应、
/// 日志停在「开始 build」这一行、既不成功也不报错"。（实测踩过，见 log.txt。）
/// 走 `--pick-app` 那条路之所以一直是好的，就是因为它是从 `spawn` 出来的线程调的。
#[crate::t::command]
fn open_app_picker(want: Option<String>) {
    // 先回一个空值给前端，别让页面一直 await；真正的建窗在后台线程完成。
    // r59：`want` = "path" 时这个覆盖层用来**挑一个应用的完整路径**
    //       （快捷键引擎的「绑定应用」），否则还是老用途（挑程序名进黑白名单）。
    let w = want.unwrap_or_default();
    std::thread::spawn(move || {
        open_app_picker_impl(&w);
    });
}

/// 真正的建窗逻辑。必须从**非命令调用栈**的线程进来（见 `open_app_picker` 注释）。
pub(crate) fn open_app_picker_impl(want: &str) {
    let a = app();
    if let Some(w) = a.get_webview_window("picker") {
        let _ = w.close();
        win::wait_until(800, || a.get_webview_window("picker").is_none());
    }
    let (vx, vy, vw, vh) = win::virtual_screen();
    let a2 = a.clone();
    // r59：`want=path` 让覆盖层去调 pick_app_path_at（回完整路径），
    //       否则还是老行为（pick_app_at，回程序名进黑白名单）。
    let url_path: std::path::PathBuf = if want == "path" {
        "picker.html?want=path".into()
    } else {
        "picker.html".into()
    };
    let _ = a.run_on_main_thread(move || {
        let mut b = WebviewWindowBuilder::new(&a2, "picker", WebviewUrl::App(url_path))
            .title("QS-Picker")
            .position(vx as f64, vy as f64)
            .inner_size(vw as f64, vh as f64)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .focused(true);
        // 和横条/设置窗口保持同一套 WebView2 参数，否则环境冲突建不起来
        let wa = wv_args();
        if !wa.is_empty() {
            b = b.additional_browser_args(&wa);
        }
        match b.build() {
            Ok(w) => {
                let _ = w.set_focus();
                win::log("picker: built");
            }
            Err(e) => win::log(&format!("picker: build failed: {e}")),
        }
    })
    .map_err(|e| win::log(&format!("open_app_picker: run_on_main_thread 失败: {e}")))
    .ok();

    // 同样的看门狗：这层板子铺满全屏，万一没关掉用户就点不动东西
    let a3 = a.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        if a3.get_webview_window("picker").is_some() {
            win::log("picker: 超时仍开着，强制关闭");
            if let Some(w) = a3.get_webview_window("picker") {
                let _ = w.close();
            }
        }
    });
}

#[crate::t::command]
fn picker_cancel() {
    close_window("picker");
}

/// 从电脑里挑一个程序（.exe）加进黑白名单。
///
/// 只留文件名（notepad.exe 这种），和运行时 `foreground_exe()` 比对的形态一致 ——
/// 存全路径反而永远匹配不上。
/// 文件对话框同样必须跑在主线程（理由见 pick_icon 那条注释）。
#[crate::t::command]
fn pick_app_file(app: AppHandle) {
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("挑一个程序加进名单")
            .add_filter("程序", &["exe"])
            .pick_file();
        let Some(path) = picked else {
            win::log("pick_app_file: cancelled");
            return;
        };
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        win::log(&format!("pick_app_file: {name}"));
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://picked-app", name));
    });
}

/// 把一颗引擎加进横条 / 从横条拿掉的业务本体。
///
/// 抽成不碰 STATE、不广播的纯函数，是为了能单测 —— 命令尾部那句
/// `broadcast()` 在测试环境会 panic（`APP` 只在真机启动时初始化）。
///
/// 准入判定（#147 修）：**内置引擎、用户自定义引擎、手工改过 URL 的引擎**
/// 三路都算数。以前只认 `engines()`（内置 engines.json 那一张表）——
/// 用户自己加的引擎（搜索 / 打开 / 快捷键三类自定义）在里面一个都查不到，
/// 于是从面板右键「固定到横条」或设置页「加到横条」都会在这里静默 return：
/// 用户看到的就是「点了添加到横条，什么都没发生」。快捷键类尤其明显，
/// 因为它只能通过「添加引擎 → 快捷键」这条路创建，必然是自定义引擎。
pub(crate) fn toggle_bar_engine_impl(cfg: &mut Config, engine: &str, on: bool) {
    // 「@ocr」是 OCR 按钮的哨兵，不是真引擎；这里放行它，
    // 用户就能像摆普通引擎一样把 OCR 加进/移出横条，并拖到想要的位置。
    // 「@fav:<id>」是收藏夹目录的哨兵，同理放行。
    // 「@app:<id>」是外部软件的哨兵，同理 —— 但要多查一步：
    // 软件已经被删掉时不能把一根悬空哨兵又塞回去（那正是设置页
    // 「横条上的引擎」显示乱码的来路）。
    if on
        && engine != config::BAR_OCR
        && engine != config::BAR_IMG
        && engine != config::BAR_TRANS
        && engine != config::BAR_WRAP
        /* v2.12.0：二维码解析（@qr）也是"能被摆进横条的一等成员"——
         * 少了这一行，设置页点「加到横条」会在后端被当成不认识的引擎拒掉，
         * 表现是"点了没反应、列表也不变"。 */
        && engine != config::BAR_QR
        /* v2.12.2：二维码生成（@qrmake）同理 —— 它也要能被摆进横条。 */
        && engine != config::BAR_QRMAKE
        /* v2.23.3：万能框选（@any）同理。少了这一行，设置页那颗「＋ 加进横条」
         * 会在后端被当成"不认识的引擎"静默拒掉：点了没反应、列表也不变
         * （和上面几条注释里记的是同一个坑）。 */
        && engine != config::BAR_ANY
        && engine != config::BAR_FAVQUICK
        && !config::is_wrap_sentinel(engine)
        && !config::is_text_sentinel(engine)
        /* v2.13.1：绑定模型的格子（`@ocr:baidu` / `@ocr:a+b` / `@img:<id>` /
         * `@trans:<id>`）也是横条的一等成员 —— 少了这一行，设置页「加到横条」
         * 会在后端被当成不认识的引擎静默拒掉（点了没反应、列表也不变）。 */
        && !config::is_model_sentinel(engine)
        && !config::is_fav_sentinel(engine)
        && !config::is_app_sentinel(engine)
    {
        /* ⚠ 这道闸**只在"加进去"时管**（`on == true`），移出（`on == false`）永远放行。
         *
         * 移出要是也被拦，用户就彻底没办法清掉一条坏数据了 —— 设置页那颗
         * 「从横条移除」会变成点不动的假按钮，而横条上本来就画不出来，
         * 用户只能手动改 config.json。 */
        // 和 engine_entry() 同一个准入口径（url_overrides > custom_engines >
        // 内置），但必须用**手里这把锁里的 cfg** 现算 —— engine_entry 自己会
        // 去锁 st().cfg，在已持锁的情况下调它是自锁死等。
        //
        // ⚠ 自定义引擎还得是**能用**的那一条（快捷键类要有按键序列、其余类要有
        //   地址）。理由见 config::repair_dead_custom_engines 的注释：空壳定义
        //   在横条上画不出来（前端合并目录时就跳过了），放进去只会变成
        //   「设置里显示已在横条、横条里什么都没有」的幽灵。
        let known = cfg
            .custom_engines
            .iter()
            .any(|e| e.name == engine && config::custom_engine_usable(e))
            || cfg.url_overrides.contains_key(engine)
            || engines::engines().contains_key(engine);
        if !known {
            return;
        }
    }
    if config::is_app_sentinel(engine) {
        let id = &engine[config::APP_PREFIX.len()..];
        if !cfg.apps.iter().any(|a| a.id == id) {
            return;
        }
    }
    /* r72：识图按钮（`@img`）在/不在横条上，和「加到划条横条」那个开关是
     * 同一件事的两面 —— 一边动了另一边必须跟着动，否则设置页会出现
     * 「开关关着、列表里却有它」（用户点移出后又看见它）这种自相矛盾。 */
    let mut changed = false;
    if engine == config::BAR_IMG && cfg.img_add_to_bar != on {
        cfg.img_add_to_bar = on;
        changed = true;
    }
    /* v2.23.80：翻译按钮（`@trans`）和识图同一个坑 —— `ensure_trans_bar_sentinel`
     * 每次启动都会补哨兵，所以「移出」必须记进 `trans_add_to_bar`，否则重启
     * 之后它又回到横条上（用户报的原话）。
     * 同时把迁移标记置上：老配置的推断已经跑过（或这是全新配置），
     * 之后的成员资格**只**听用户。 */
    if engine == config::BAR_TRANS {
        cfg.trans_bar_migrated = true;
        if cfg.trans_add_to_bar != on {
            cfg.trans_add_to_bar = on;
            changed = true;
        }
    }
    /* v2.23.75：`@favquick` 的成员资格历史上由 `fav_quick_show` 控制。
     * 两处必须同步，否则移出后下次启动又被 `load()` 的兼容迁移补回来。 */
    if engine == config::BAR_FAVQUICK && cfg.fav_quick_show != on {
        cfg.fav_quick_show = on;
        changed = true;
    }
    let has = cfg.bar_list.iter().any(|n| n == engine);
    if on && !has {
        cfg.bar_list.push(engine.to_string());
        changed = true;
    } else if !on && has {
        cfg.bar_list.retain(|n| n != engine);
        changed = true;
    }
    if !changed {
        return;
    }
    config::save_deferred(cfg);
}

/// 拖动期间挂起「鼠标移远就收起」（见 `BAR_DRAG_HOLD`）。
///
/// 页面在长按拖起的瞬间置 true、松手/取消时置 false。**前端一定会配对调用**：
/// 拖起那条路是同一个函数的两个出口（正常收尾 + 异常收尾），不会漏。
/// 万一页面中途崩了，下一次唤起横条会重新置 false（`dismiss_bar` 里也清一遍）。
/// 诊断：横条句柄到底指到哪个窗口（类名 / 标题 / 可见 / 屏幕矩形）。
///
/// 这条路是为"给横条做原生悬停提示"准备的 —— TTM_ADDTOOL 需要一个**真实的
/// owner 窗口**，而项目用的是自建宿主垫层，`bar_hwnd()` 拿到的句柄语义不能想当然。
/// 打印类名是最快的判别法：类名不对，说明它根本不是那个顶层窗。
#[crate::t::command]
fn window_debug() -> String {
    let bar = bar_hwnd();
    let mut out = format!("bar: {}", win::window_info(bar));
    // 桌面窗口的类名对照一下，确认枚举/取值方式本身没写错
    unsafe {
        let d = windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow();
        out.push_str(&format!(" | desktop: {}", win::window_info(d)));
    }
    out
}

