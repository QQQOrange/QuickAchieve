//! 引擎图标：挑图、从 exe 取图标、内置图标补拉、图标编辑器会话。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`APP`, `app`, `broadcast`, `cfg_snapshot`, `cfg_with`, `close_window`, `icon_data_url_cached`, `show_after_ready`, `st`, `wv_args`

use super::*;
use crate::shortcuts::{open_app};
use crate::img_tools::{read_icon_src};

/* ================================================================== */
/* r88：把「绑定应用」的图标拿来当引擎图标                                 */
/* ================================================================== */

/// 用户要求：「快捷键引擎要增加一个功能，那就是当我选择了某一个应用的时候，
/// 就能够把那个应用的图标作为软件里显示的图标。」
///
/// 所以这个命令在**选中应用之后**调：从那个 exe 里抠出图标、存成 PNG、
/// 写进 `overrides`（和用户手动"换图标"走的是**同一条**落库通路）。
///
/// # 为什么要落成 PNG 文件，而不是直接把 RGBA 塞给前端
///
/// 因为 `overrides` 机制的值是**文件名**（`icons/<引擎名>.png`），图标要能
/// 跨会话存活、能被备份/WebDAV 同步、能被"恢复默认图标"清掉 —— 这些都依赖
/// "它是个真实文件"。直接给前端 data URL 的话，刷新页面就没了。
///
/// # 尺寸取 256
///
/// 横条上图标 28~40px、设置页列表也就 40px 上下，256 足够覆盖各种 DPI
/// （2x 屏上 40px 图标实际要 80px 源图）。取太大浪费磁盘与同步体积。
///
/// # 失败时的行为
///
/// **静默失败**（只写日志）。这个功能是"锦上添花"：用户选了个应用但没有
/// 图标资源（有些 exe 就是这么精简），弹个错反而打扰他。引擎照常能用，
/// 只是显示字母徽标。
#[crate::t::command]
fn app_icon_from_exe(engine: String, exe: String) {
    win::log(&format!("app_icon_from_exe: engine={engine} exe={exe}"));
    std::thread::spawn(move || app_icon_from_exe_worker(&engine, &exe));
}

/// app_icon_from_exe 的主体。
///
/// v2.23.129 从命令里抽出来：**内置软件引擎启动时也要干同一件事**
/// （见 spawn_builtin_icon_pull），两边必须是同一份逻辑，否则
/// 「用户手动取一次图标」和「启动自动取」会长得不一样。
fn app_icon_from_exe_worker(engine: &str, exe: &str) {
    /* ⚠ 用户选的可能是个 .lnk 快捷方式（开始菜单里基本都是），也可能直接是 exe。
     *
     * 一开始以为要"先把 .lnk 解析成目标 exe、再去抠图标"，还打算自己实现
     * COM 的 IShellLink。**实测发现不用**：SHGetFileInfoW 走的是 shell 的
     * 图标解析，shell 自己会读快捷方式的目标 —— 对 .lnk 直接有效
     * （而 PrivateExtractIconsW 对 .lnk 返回 0，它只认带图标资源的文件）。
     *
     * 所以 extract_app_icon 内部已经是"先试直读（大图）、失败退 shell"，
     * 两条路都在 win.rs 里，这里原样把路径传进去就行。 */
    let Some((w, h, rgba)) = win::extract_app_icon(exe, 256) else {
        win::log(&format!("app_icon_from_exe: {exe} 里没取到图标，保持原样"));
        return;
    };
    let Some(png) = encode_rgba_png(w, h, &rgba) else {
        win::log("app_icon_from_exe: PNG 编码失败");
        return;
    };

    // 落盘：直接写进 icons 目录（文件名按引擎名规整，和 stash_icon 同一口径）
    let Some(file) = write_engine_icon_png(engine, &png) else {
        win::log("app_icon_from_exe: 写图标文件失败");
        return;
    };
    let mut cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return,
    };
    if let Some(old) = cfg.overrides.insert(engine.to_string(), file) {
        if old != cfg.overrides[engine] {
            config::drop_icon(&old);
        }
    }
    config::save_deferred(&cfg);
    drop(cfg);
    broadcast();
    win::log(&format!("app_icon_from_exe: 已把 {engine} 的图标换成程序图标"));
}

/// 内置软件引擎的图标键 -> 现成的 exe 路径（拿不到就没有）。
///
/// 三个条件缺一不可：路径真的在盘上、overrides 里没有这个键、
/// icons 目录里也还没有同名 PNG。后者意味着「以前抠过了」——
/// 用户之后手动换过图也不会被覆盖（那时 overrides 里已经有键了）。
fn builtin_icon_target(key: &str, url: &str, taken: &std::collections::HashMap<String, String>) -> Option<String> {
    if taken.contains_key(key) {
        return None;
    }
    let exe = config::app_local_path(url)?;
    if !std::path::Path::new(&exe).is_file() {
        return None;
    }
    let safe: String = key
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if config::icons_dir().join(format!("{safe}.png")).exists() {
        return None;
    }
    Some(exe)
}

/// 启动后给「内置软件引擎」自动拉一次图标（v2.23.129）。
///
/// 用户要求：「同时拉取欧路词典的图标」。放在启动后而不是首次启动时，
/// 是因为他要**先把 exe 装上、或者先指明路径** —— 装好之后重启一次就能拿到，
/// 不装也完全不影响软件本身（没图标的格子显示首字徽标）。
///
/// 延迟 1.2 秒再动手：启动瞬间在抢 CPU（建窗、装钩子），
/// 抠图标要读 exe 资源、耗几十毫秒，不该挤在这时候。
pub(crate) fn spawn_builtin_icon_pull() {
    let jobs: Vec<(String, String)> = {
        let cfg = cfg_snapshot();
        cfg.apps
            .iter()
            .filter_map(|a| {
                let key = config::app_icon_key(&a.id);
                builtin_icon_target(&key, &a.url, &cfg.overrides).map(|exe| (key, exe))
            })
            .collect()
    };
    if jobs.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        for (key, exe) in jobs {
            win::log(&format!("内置软件图标: 从 {exe} 抠图标 -> {key}"));
            app_icon_from_exe_worker(&key, &exe);
        }
    });
}

/// 本机程序不在盘上时的补救流程（v2.23.129）。
///
/// 内置欧路词典的路径是按"常规目录 + 注册表"猜出来的，装在 D 盘 / 删了重装的
/// 机器上就是空的。这时**不直接报错**（用户根本不知道设置页在哪），而是：
///   ① 问一句「找不到 xx 的程序，要现在指定吗」；
///   ② 要在主线程弹文件框（rfd 那套坑见 pick_app 的注释）；
///   ③ 选到的路径写回**同一个 id** —— 横条格子、图标键都不动；
///   ④ 然后照常启动，用户感觉只是"多点了一下"。
///
/// 整段跑在新线程里：open_app 是同步命令、跑在主线程，在这里等文件对话框
/// 会把整个软件冻住（和建窗死锁同一类问题）。
pub(crate) fn fix_missing_app_exe(id: String, text: Option<String>) -> Result<(), String> {
    let cfg = cfg_snapshot();
    let Some(app) = cfg.apps.iter().find(|a| a.id == id).cloned() else {
        return Err("这个软件已经不在了".into());
    };
    std::thread::spawn(move || {
        win::log(&format!(
            "open_app: {} 的路径不在盘上（{}），问用户要不要指定",
            app.name, app.url
        ));
        let ask = format!(
            "找不到「{}」的程序：\r\n{}\r\n\r\n要现在指定它的位置吗？\r\n选一次就记住，以后不用再选（也可以在「设置 → 软件」里改）。",
            app.name, app.url
        );
        if !win::message_box_yes_no("Quick Achieve", &ask) {
            win::log("open_app: 用户没指定位置，这次算了");
            return;
        }
        let Some(handle) = APP.get().cloned() else {
            return;
        };
        let Some(picked) = pick_app(handle) else {
            win::log("open_app: 用户在文件框里点了取消");
            return;
        };
        let item = {
            let cfg = cfg_snapshot();
            match config::clean_app_full(
                &cfg,
                &app.name,
                &picked,
                &app.kind,
                &app.args,
                app.admin,
                Some(&app.id),
            ) {
                Ok(mut it) => {
                    it.id = app.id.clone();
                    it
                }
                Err(e) => {
                    win::message_box("Quick Achieve", &format!("这个位置不能用：{e}"));
                    return;
                }
            }
        };
        {
            let mut cfg = match st().cfg.lock() {
                Ok(c) => c,
                Err(_) => return,
            };
            match cfg.apps.iter_mut().find(|a| a.id == app.id) {
                Some(slot) => *slot = item.clone(),
                None => cfg.apps.push(item.clone()),
            }
            config::save_deferred(&cfg);
        }
        broadcast();
        win::log(&format!("open_app: {} 的路径已改成 {}", app.name, item.url));
        // 路径有了，照常再走一遍（这次 is_file 通过，不会再进本函数）
        if let Err(e) = open_app(app.id.clone(), text) {
            win::log(&format!("open_app: 改完路径仍然打不开（{e}）"));
            win::message_box("Quick Achieve", &e);
        }
    });
    Ok(())
}

/// 把引擎图标写成 PNG 文件，返回文件名（与 `config::stash_icon` 同口径：
/// 文件名 = 引擎名规整后 + `.png`）。
fn write_engine_icon_png(engine: &str, png: &[u8]) -> Option<String> {
    config::ensure_dirs();
    let safe: String = engine
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let file = format!("{safe}.png");
    std::fs::write(config::icons_dir().join(&file), png).ok()?;
    Some(file)
}

/// RGBA 字节 → PNG 字节。
///
/// 用项目里已有的 `image` crate（Cargo.toml 里早就在用，图标编辑器导出也走它），
/// 不为这一个功能再引一个编码器。
pub(crate) fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let img: image::RgbaImage = image::ImageBuffer::from_raw(w, h, rgba.to_vec())?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// 给设置页弹一条提示（编辑器/挑图路径都在设置页操作，toast 只发它）。
pub(crate) fn toast_settings(msg: &str) {
    if let Some(a) = APP.get() {
        let _ = a.emit_to("settings", "qs://toast", msg);
    }
}

/// r58：给「快捷键引擎 → 绑定应用」挑一个应用，返回选中路径（取消返回 None）。
///
/// 为什么不复用 `pick_icon`：那条命令挑完图要**建一个图标编辑器窗口**再落库，
/// 而这里只需要一个路径字符串。硬塞进去会让 pick_icon 多一个"这次不建窗"的
/// 分支，两条不相干的流程缠在一起。
///
/// ⚠ 对话框必须回主线程开：`rfd` 在后台线程弹窗时，DWM 会给前台窗口做 Ghost
///   替身，表现是整个横条/设置页没反应（`pick_icon` 上面那段注释记的就是这个坑）。
///   所以这里 `run_on_main_thread` + 一个 channel 把结果传回来。
/// ⚠ 超时给 300 秒：用户可能在文件对话框里翻很久目录，短了会"莫名其妙没选上"。
#[crate::t::command]
fn pick_app(app: AppHandle) -> Option<String> {
    win::log("pick_app: 打开选择应用对话框");
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("选择要绑定的应用")
            .add_filter("应用", &["exe", "lnk", "bat", "cmd"])
            .add_filter("全部文件", &["*"])
            .pick_file();
        let _ = tx.send(picked.map(|p| p.to_string_lossy().to_string()));
    });
    let got = rx.recv_timeout(std::time::Duration::from_secs(300)).ok().flatten();
    win::log(&format!("pick_app: 结果={got:?}"));
    got
}

/// 图标编辑器在给谁改、原图是什么 —— 显示名走这里统一解析：
/// `@ocr` / `@app:<id>` / `@fav:<id>` 三种哨兵都不能把原文怼给用户看
/// （用户报过"设置里出现 @app:xxxx 乱码"）。
pub(crate) fn icon_edit_name(key: &str) -> String {
    if key == config::BAR_OCR {
        return "识别图片文字（OCR）".to_string();
    }
    // r61：识图那颗按钮也有自己的图标键（@img），和 @ocr 同一套机制 ——
    // 用户要求「识图搜索的那个图标也能够自己换」。
    if key == config::BAR_IMG {
        return "识图搜索".to_string();
    }
    // v1.5.16：翻译按钮（@trans）同理。
    if key == config::BAR_TRANS {
        return "翻译".to_string();
    }
    // v2.23.3：万能框选（@any）—— 换图标 / 编辑图标时用它当标题
    if key == config::BAR_ANY {
        return "万能框选".to_string();
    }
    if let Some(id) = key.strip_prefix("@app:") {
        return cfg_with(|c| {
            c.apps
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| key.to_string())
        });
    }
    if let Some(id) = key.strip_prefix("@fav:") {
        return cfg_with(|c| {
            c.favorites
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| key.to_string())
        });
    }
    key.to_string()
}

/// 打开图标编辑器窗口（#143）。
///
/// 会话先落进进程级单例（`iconedit::SESSION`），页面 boot 时用
/// `icon_edit_load` 拉走；窗口已经开着就换会话 + 推 `qs://icon-edit-load`
/// 让页面重载，不重复建窗。
///
/// 返回 false = 窗口没建起来（调用方据此走兜底，见 pick_icon）。
pub(crate) fn open_icon_edit_win(key: &str, src: String, vector: bool) -> bool {
    let name = icon_edit_name(key);
    iconedit::set_session(iconedit::IconEditSession {
        key: key.to_string(),
        name,
        src,
        vector,
    });
    let a = app();
    if let Some(w) = a.get_webview_window("iconedit") {
        win::log("iconedit: reuse existing window");
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Some(s) = iconedit::load_session() {
            let _ = w.emit("qs://icon-edit-load", s);
        }
        return true;
    }
    let a2 = a.clone();
    // run_on_main_thread 只有「程序正在退出」时会失败 —— 那正是需要调用方
    // 走兜底（直接落库）的场景，所以把结果如实报回去。
    a.run_on_main_thread(move || {
        let mut b = WebviewWindowBuilder::new(&a2, "iconedit", WebviewUrl::App("iconedit.html".into()))
            .title("编辑图标 —— Quick Achieve")
            .inner_size(760.0, 600.0)
            .min_inner_size(560.0, 460.0)
            .resizable(true)
            .center()
            // 同 OCR / 设置窗口：先隐藏，等页面首帧画完（icon_edit_ready）再亮，
            // 免得用户先看到一块没内容的原生黑底（WebView2 首帧是异步的）。
            .visible(false)
            .background_color(if win::apps_use_light_theme().unwrap_or(true) {
                crate::t::window::Color(245, 246, 248, 255)
            } else {
                crate::t::window::Color(23, 24, 28, 255)
            });
        // 必须和横条窗口用同一套 WebView2 参数，否则环境配置冲突、窗口建不起来
        let wa = wv_args();
        if !wa.is_empty() {
            b = b.additional_browser_args(&wa);
        }
        match b.build() {
            Ok(w) => {
                win::log("iconedit: built ok (hidden, 等页面 ready)");
                // 关窗即清场：会话是临时的，下一颗图标进来必须是新的一份
                w.on_window_event(|e| {
                    if matches!(
                        e,
                        crate::t::WindowEvent::CloseRequested { .. } | crate::t::WindowEvent::Destroyed
                    ) {
                        iconedit::clear_session();
                        /* v3.0.1：顺手把常驻的 ONNX 会话也放掉。
                         * 以前只有「新模型进来 + 超过 2 个」才 FIFO 淘汰，
                         * 用户换着试两个大模型后进程一直背着 ~400MB，窗口关掉也不还。 */
                        let n = crate::aimatte::release_all();
                        if n > 0 {
                            win::log(&format!("iconedit: 已释放 {n} 个 ONNX 会话"));
                        }
                    }
                });
                // 兜底：ready 信号 2.5 秒没来也亮出来，不能开着看不见
                let w2 = w.clone();
                crate::tasks::spawn_later(Duration::from_millis(2500), move || {
                    if !w2.is_visible().unwrap_or(false) {
                        win::log("iconedit: ready 超时，兜底显示");
                        let _ = w2.show();
                        let _ = w2.set_focus();
                    }
                });
            }
            Err(e) => win::log(&format!("iconedit: build failed: {e}")),
        }
    })
    .is_ok()
}

/// 前端「编辑」入口：给已有图标打开编辑器。
///
/// 原图三级：overrideIcons（图库挑的）→ icons 目录同名默认图（#138）→
/// 前端传的兜底 src（内置 iconFile 由设置页 fetch 成 data URL 递进来）。
/// 三级都空（字母徽标）就提示先挑一张图，不开空编辑器。
#[crate::t::command]
fn open_icon_editor(key: String, src_hint: Option<String>) {
    win::log(&format!("open_icon_editor: {key}"));
    let mut src = String::new();
    let mut vector = false;
    if let Some(file) = cfg_with(|c| c.overrides.get(&key).cloned()) {
        if let Some(url) = icon_data_url_cached(&config::icons_dir().join(&file), &file) {
            src = url;
            vector = file.to_ascii_lowercase().ends_with(".svg");
        }
    }
    if src.is_empty() {
        // #138：icons 目录里「文件名 = 引擎名」的默认图（大小写不敏感，
        // 和前端 qsDirIconFor 同口径 —— Windows 文件名本来就不分大小写）
        for (stem, path) in config::dir_icon_defaults() {
            if !stem.eq_ignore_ascii_case(&key) {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()).map(|s| s.to_string()) else {
                continue;
            };
            if let Some(url) = icon_data_url_cached(&path, &fname) {
                src = url;
                vector = fname.to_ascii_lowercase().ends_with(".svg");
                break;
            }
        }
    }
    if src.is_empty() {
        if let Some(h) = src_hint.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            src = h.to_string();
            vector = h.to_ascii_lowercase().contains(".svg");
        }
    }
    if src.is_empty() {
        toast_settings("这个引擎还没有图标，先点「换图标」挑一张");
        return;
    }
    // ⚠ 建窗前必须脱开命令调用栈（和 open_settings / pick_icon 同一个坑）：
    //   同步命令跑在主线程，而 tauri-runtime-wry 的 run_on_main_thread 在
    //   **主线程上是当场内联执行**的（send_user_message 里
    //   `current_thread().id() == main_thread_id` 分支直接调 handle_user_message）
    //   —— open_icon_edit_win 里的 WebviewWindowBuilder::build() 会直接在
    //   本次 invoke 栈里跑，回头等一把 invoke 还没释放的锁 → 死锁。
    //   现象极具迷惑性：点了「编辑图标」毫无反应、日志停在
    //   `open_icon_editor: <键>` 这一行、之后所有命令都不再执行
    //   （r31 探针 B 段全挂「连不上 iconedit.html」就是这个）。
    let key2 = key.clone();
    std::thread::spawn(move || {
        open_icon_edit_win(&key2, src, vector);
    });
}

/// 编辑器页面 boot 时拉会话（key / 显示名 / 原图 / 是不是矢量图）。
#[crate::t::command]
fn icon_edit_load() -> Option<iconedit::IconEditSession> {
    iconedit::load_session()
}

/// 页面首帧画完：把隐藏的编辑器窗口亮出来（同 ocr_ready / settings_ready）。
#[crate::t::command]
fn icon_edit_ready() {
    show_after_ready("iconedit");
}

/// 「自动抠图」：把图标的背景抠成透明，返回处理后 PNG 的 data URL
/// + 抠掉的像素数 + 是否没找到主体。
///
/// # 同步命令
///
/// AI 推理 140~1000ms（视模型），仍在可接受范围；铺线程反而要多传一遍大图字节，
/// 这里保持同步 —— 前端已经用 `busy` 状态盖住了等待期。
///
/// # 演进
///
/// · r77：`keep` —— 手动补描保护蒙版。
/// · r79：算法换成颜色解混。
/// · r80：换成 **AI 抠图**，并删掉本地算法（用户要求「原来那个直接去掉」）。
///   所以现在不可用时返回**明确错误**（含去哪打开/下载），不再静默回退。
/// · r80b：新增 **AI 参数**（`params`）—— 用户要求「在编辑画面里面多添加一些
///   与这些模型相关的参数」。见 `aimatte::Params` 的字段说明。
///
/// ⚠ `async`：这张图要解码 + 跑一次 ONNX 推理（首次含模型加载，140~1000ms）
///   + PNG 编码，全是同步 CPU 活。同步命令会把 UI 线程占住，表现为
///   "点了抠图，整个编辑器卡一下、连进度提示都不刷新"。
#[crate::t::command]
async fn icon_remove_bg(
    src: String,
    keep: Option<iconedit::KeepMask>,
    params: Option<aimatte::Params>,
    model_id: Option<String>,
) -> Result<Value, String> {
    let (mime, bytes) = read_icon_src(&src)?;
    if mime.contains("svg") {
        return Err("SVG 是矢量图，没有位图背景可以消除".to_string());
    }
    let p = params.unwrap_or_default();
    let t0 = std::time::Instant::now();
    let (png, removed, no_bg) =
        iconedit::remove_background_ex(&bytes, keep.as_ref(), &p, model_id.as_deref())?;
    win::log(&format!(
        "icon_remove_bg: removed={removed} 描边={} 无背景={no_bg} 模型={} 参数={} 耗时={}ms",
        keep.is_some(),
        model_id.as_deref().unwrap_or("(默认)"),
        p.summary(),
        t0.elapsed().as_millis()
    ));
    Ok(json!({
        "src": config::data_url("iconedit.png", &png),
        "removed": removed,
        // 这张图可能压根没有主体可分（AI 找不到前景）——
        // 界面据此提示"这张图看不出主体"，而不是让用户以为按钮坏了
        "noBackground": no_bg,
        // 回显这次实际用的参数与模型名：用户调参数/换模型时要知道"这次是什么配置的结果"
        "usedModel": model_id.clone().unwrap_or_default(),
        "elapsedMs": t0.elapsed().as_millis() as u64,
    }))
}

/// data URL 的 MIME → 文件扩展名。
///
/// ⚠ 必须先把 `;base64` 参数切掉。`read_icon_src` 原样返回
/// `image/jpeg;base64`，以前直接 `rsplit('/')` 得到 `jpeg;base64`，
/// 所有分支都匹配不到，最终一律落成 `.png` —— JPEG/SVG 内容却顶着
/// .png 后缀，导出/横条显示都可能坏。
pub(crate) fn icon_ext_from_mime(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match base.rsplit('/').next().unwrap_or("") {
        "png" => "png",
        "jpeg" | "jpg" => "jpg",
        "svg+xml" => "svg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "x-icon" | "vnd.microsoft.icon" => "ico",
        _ => "png",
    }
}

/// 保存处理结果：写 icons 目录 + 更新 overrideIcons + 广播。
///
/// 扩展名按 src 的 mime 推导（处理结果恒为 PNG；SVG 原样应用时还是 SVG），
/// 与 `stash_icon` / `restore_icon` 同一套 `<安全键>.<扩展名>` 命名。
#[crate::t::command]
fn icon_editor_save(src: String) -> Result<String, String> {
    let Some(session) = iconedit::load_session() else {
        return Err("编辑会话已过期，请重新打开编辑器".to_string());
    };
    let (mime, bytes) = read_icon_src(&src)?;
    let ext = icon_ext_from_mime(&mime);
    // 和 stash_icon 同一套安全化：键里的 @ : / 之类全变下划线
    let safe: String = session
        .key
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let file = format!("{safe}.{ext}");
    config::ensure_dirs();
    std::fs::write(config::icons_dir().join(&file), &bytes)
        .map_err(|e| format!("图标文件写不进去：{e}"))?;
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("配置锁被占用，保存失败".to_string()),
        };
        if let Some(old) = cfg.overrides.insert(session.key.clone(), file.clone()) {
            if old != file {
                config::drop_icon(&old); // 旧文件没人引用了，别留在目录里占地
            }
        }
        config::save_deferred(&cfg);
    }
    broadcast();
    win::log(&format!("icon_editor_save: {} -> {file}", session.key));
    toast_settings("图标已更新");
    Ok(file)
}

/// 关编辑器（取消 / 右上角 X / Esc 都走这里）。
#[crate::t::command]
fn close_icon_editor() {
    close_window("iconedit");
    iconedit::clear_session();
}

