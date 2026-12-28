//! 设置窗口与杂项：开设置页、备份目录、清理旧备份、日志、退出。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`app`, `app_locked`, `binwatch_tick`, `cfg_with`, `focus_lock_window`, `wv_args`

use super::*;

/* v2.23.131：这里原本有三个 IPC 命令 —— `glass_take`（前端取预抓的背景）、
 * `glass_capture`（实时重抓）、`glass_exclude`（把横条对抓屏隐身）。
 * 「液态玻璃」和「磨砂」两套外观摘掉之后它们没有任何调用方，全部删除。
 * 前端 `bar.js` 里对应的 `invoke('glass_*')` 和 `listen('qs://glass')`
 * 也一并摘掉了 —— 两边必须同时删，漏一边就是"调用了不存在的命令"。 */

/* ================================================================== */
/* 设置窗口 / 杂项                                                     */
/* ================================================================== */

/// 设置页的 IPC 是否已经「活过」——页面在 goto-tab / focus-engine 的
/// listen 回调里收到过一次控制事件就会置 true。
///
/// 为什么需要它：首建设置窗时 focus/tab 的补发线程以前是无脑补 24 次
/// （1.44s）。页面 listen 注册好之后，尾巴上那些迟到的 emit 会把调用方
/// （或用户自己）后来切的分页整个冲掉 —— 真实场景：打开设置后 1.4 秒内
/// 手动点别的分页会被弹回去；探针里 open_settings(tab:'engines') 被尾巴
/// 上的 general 冲回通用页，引擎列表整段藏在隐藏分页里全测不到。
/// 现在页面收到过一次控制事件就补发即停（丢了的那次会被后续补发放下，
/// 收到即停不会漏最后一次）。
static SETTINGS_PAGE_LIVE: AtomicBool = AtomicBool::new(false);

/// 设置页 listen 回调收到控制事件后的「回声」：置 SETTINGS_PAGE_LIVE。
#[crate::t::command]
fn qs_page_ack() {
    SETTINGS_PAGE_LIVE.store(true, Ordering::Relaxed);
}

/* ---------------- r75：设置窗口「关掉一段时间后真销毁」 ----------------
 *
 * 为什么：用户点 X 关设置页时，以前是 prevent_close + hide —— 窗口留着，
 * 下次打开是"秒开"。代价是**那一整棵 WebView2 常驻**：真机实测（tools/archive/r75-mem-states.js）
 * 横条单独跑 410MB WS，把设置页开出来就 +185MB，铺满「全部引擎」再 +150MB。
 * 用户一天里可能只开一两次设置，为"秒开"把 200~300MB 摁在内存里不划算。
 *
 * 现在的口径：**关掉后 3 分钟内再打开，仍然走 hide 那条路（秒开）**；超过就
 * 由后台回收线程真正 destroy 掉，内存还给系统。之后要设置页就重建一次
 * （open_settings_win 本来就有"没有窗口就建"的分支，行为不变）。
 *
 * ⚠ destroy() 不走 CloseRequested（见 tauri-runtime-wry 的 WindowMessage::Destroy），
 *   所以不会和 prevent_close 那条路互相咬着；回收前再核一次 is_visible，
 *   用户在这几秒里又打开了就不销毁。 */
pub(crate) static SETTINGS_HIDDEN_AT: AtomicU64 = AtomicU64::new(0);
/// 建窗互斥：设置窗的 build() 是异步的，双击/菜单可能同时进来两次；
/// 两个 WebView2 同时建同一个 label 会以 0x80010108（RPC 断开）失败。
static SETTINGS_BUILDING: AtomicBool = AtomicBool::new(false);
/// 建窗失败后的自动重试次数（只在主线程里读写）。
static SETTINGS_BUILD_RETRY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// 设置窗口关掉后多久真正销毁（秒）。0 = 关闭这个特性（与旧行为完全一致）。
const SETTINGS_IDLE_DESTROY_SECS: u64 = 180;

pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 后台回收线程：每 5 秒看一眼「设置窗是否还被隐藏着且已经超过阈值」。
/// 单独一条线程而不是每次关窗起一个 sleep —— 后者会攒出一串待唤醒线程，
/// 而且窗口被重建之后旧线程还会去操作新窗口。
fn settings_reaper_tick() {
    let limit = settings_idle_secs();
    let at = SETTINGS_HIDDEN_AT.load(Ordering::Relaxed);
    if limit == 0 || at == 0 {
        return;
    }
    if now_unix().saturating_sub(at) < limit {
        return;
    }
    // 窗口可能已经被重建 / 又被用户打开了：拿不到或可见就都不销毁，
    // 并把时间戳清掉（下次关窗会重新记）。
    let Some(w) = app().get_webview_window("settings") else {
        SETTINGS_HIDDEN_AT.store(0, Ordering::Relaxed);
        return;
    };
    if w.is_visible().unwrap_or(true) {
        SETTINGS_HIDDEN_AT.store(0, Ordering::Relaxed);
        return;
    }
    match w.destroy() {
        Ok(()) => {
            SETTINGS_HIDDEN_AT.store(0, Ordering::Relaxed);
            SETTINGS_PAGE_LIVE.store(false, Ordering::Relaxed);
            win::log("settings: 关闭已超时，销毁窗口回收内存（下次打开重建）");
        }
        Err(e) => win::log(&format!("settings: 销毁失败（{e}），下轮再试")),
    }
}

/// v2.23.93：binwatch + 设置窗回收合并成一条 housekeeping 线程。
///
/// 以前是两条线程各睡各的（20s / 5s），现在按"最近到期时间"只睡一次；
/// 两条任务互不阻塞，空闲时唤醒次数不变，但少一个常驻线程和一份调度。
pub(crate) fn spawn_housekeeping() {
    win::log(&format!("binwatch: 我这一版是 {RUNTIME_VERSION}，开始盯着 exe 有没有被换"));
    std::thread::Builder::new()
        .name("qs-house".into())
        .spawn(|| {
            let reaper_on = settings_idle_secs() > 0;
            let start = std::time::Instant::now();
            let mut next_bin = start + Duration::from_secs(45);
            let mut next_reap = start + Duration::from_secs(5);
            loop {
                let now = std::time::Instant::now();
                let deadline = if reaper_on { next_bin.min(next_reap) } else { next_bin };
                if deadline > now {
                    std::thread::sleep(deadline - now);
                }
                let now = std::time::Instant::now();
                if now >= next_bin {
                    if binwatch_tick() {
                        return;
                    }
                    next_bin = now + Duration::from_secs(20);
                }
                if reaper_on && now >= next_reap {
                    settings_reaper_tick();
                    next_reap = now + Duration::from_secs(5);
                }
            }
        })
        .ok();
}
/// 空闲销毁阈值（秒）。`QS_SETTINGS_IDLE_SECS` 是**仅测试用**的覆盖口：
/// 真机验这条链路不能等三分钟，探针把它设成个位数即可。
/// 0 = 关掉这个特性（行为与本轮之前完全一致）。
fn settings_idle_secs() -> u64 {
    /* v3.0.6：改走逃生口门。原来裸读 `std::env::var`，release 下任何人只要能
     * 注入环境变量就能把设置窗口的空闲销毁阈值改掉 —— 设成 0 等于关掉"设置窗口
     * 闲置后销毁"，让一个装着明文凭据的窗口长期驻留在内存里。
     * `test_escape_hatch` 在 release 下恒 `None`，回落到默认阈值。 */
    crate::win::test_escape_hatch("QS_SETTINGS_IDLE_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(SETTINGS_IDLE_DESTROY_SECS)
}

pub(crate) fn open_settings_win(focus: Option<String>, tab: Option<String>) {
    let a = app();
    /* v1.5.13：未解锁不许开设置 —— 否则"密码还没输就能改设置"，锁屏形同虚设。 */
    if app_locked() {
        win::log("settings: 未解锁，拒绝打开");
        focus_lock_window();
        return;
    }
    if let Some(w) = a.get_webview_window("settings") {
        win::log("settings: reuse existing window");
        // r75：窗口又露头了 —— 取消"空闲销毁"的计时
        SETTINGS_HIDDEN_AT.store(0, Ordering::Relaxed);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Some(f) = focus {
            let _ = w.emit("qs://focus-engine", f);
        }
        if let Some(t) = tab {
            let _ = w.emit("qs://goto-tab", t);
        }
        return;
    }

    if SETTINGS_BUILDING.swap(true, Ordering::SeqCst) {
        win::log("settings: 已有一次建窗在进行，忽略重复请求");
        return;
    }
    win::log("settings: building window");
    let a2 = a.clone();
    let f2 = focus.clone();
    let t2 = tab.clone();
    let queued = a.run_on_main_thread(move || {
        let mut sb = WebviewWindowBuilder::new(&a2, "settings", WebviewUrl::App("settings.html".into()))
            .title("Quick Achieve 设置")
            .inner_size(780.0, 660.0)
            .min_inner_size(600.0, 460.0)
            .resizable(true)
            .center()
            // 同 OCR 窗口：**先隐藏**，等页面首帧画完（settings_ready）再显示。
            // 不这么做的话，用户点开设置会先看到一块没内容的原生黑底
            // （WebView2 渲染第一帧是异步的）。底色和 settings 的 --bg 对齐。
            .visible(false)
            .background_color(if win::apps_use_light_theme().unwrap_or(true) {
                crate::t::window::Color(245, 246, 248, 255)
            } else {
                crate::t::window::Color(23, 24, 28, 255)
            });
        // 必须和横条窗口用同一套 WebView2 参数，否则环境配置冲突、窗口建不起来
        let wa = wv_args();
        if !wa.is_empty() {
            sb = sb.additional_browser_args(&wa);
        }
        let built = sb.build();
        match built {
            Ok(w) => {
                win::log("settings: built ok (hidden, 等页面 ready)");
                SETTINGS_BUILDING.store(false, Ordering::SeqCst);
                SETTINGS_BUILD_RETRY.store(0, Ordering::SeqCst);
                // r75：新窗口从"隐藏待销毁"的候选里摘出去
                SETTINGS_HIDDEN_AT.store(0, Ordering::Relaxed);
                // 隐藏窗口拿不到焦点，不在这里 set_focus（见 show_after_ready）
                // 兜底：ready 信号没来也要把窗口亮出来，不能开着看不见
                let w2 = w.clone();
                crate::tasks::spawn_later(Duration::from_millis(2500), move || {
                    if !w2.is_visible().unwrap_or(false) {
                        win::log("settings: ready 超时，兜底显示");
                        let _ = w2.show();
                        let _ = w2.set_focus();
                    }
                });
                // 首次建窗时 focus / tab 都要在页面 ready 之后补发几次：
                // 页面脚本还没跑起来时 emit 会丢。
                // ⚠ 这两件事必须**各自独立**判断。以前 tab 的补发被套在
                //   `if let Some(f) = f2` 里面，于是「只给 tab、没给 focus」时
                //   （收藏夹面板点「设置…」恰恰就是这样：focusEngine=null）整段不执行，
                //   新开的设置窗停在默认分页 —— 跳错页的另一半原因就在这。
                if f2.is_some() || t2.is_some() {
                    // 新的一次页面生命：先把「活过」标志清掉，让补发线程对
                    // 这一次负责（上一辈子置过的标志不能管这辈子）。
                    SETTINGS_PAGE_LIVE.store(false, Ordering::Relaxed);
                    let w3 = w.clone();
                    let f3 = f2.clone();
                    let t3 = t2.clone();
                    std::thread::spawn(move || {
                        for _ in 0..24 {
                            // 页面已经实到过一次控制事件 → listen 注册好了，
                            // 迟到的补发只会把后来切的分页冲掉，见
                            // SETTINGS_PAGE_LIVE 注释。停止补发。
                            if SETTINGS_PAGE_LIVE.load(Ordering::Relaxed) { break; }
                            std::thread::sleep(Duration::from_millis(60));
                            if let Some(f) = f3.clone() {
                                let _ = w3.emit("qs://focus-engine", f);
                            }
                            if let Some(t) = t3.clone() {
                                let _ = w3.emit("qs://goto-tab", t);
                            }
                        }
                    });
                }
            }
            Err(e) => {
                SETTINGS_BUILDING.store(false, Ordering::SeqCst);
                win::log(&format!("settings: build failed: {e}"));
                /* 0x80010108 这类 RPC 断开会偶发在窗口刚销毁 / 另一个
                 * WebView2 正在建的时候。自动重试两次；仍失败就让用户再点，
                 * 不再无限重试（真的没有运行时的话重试多少次都没用）。 */
                let n = SETTINGS_BUILD_RETRY.load(Ordering::SeqCst);
                if n < 2 {
                    SETTINGS_BUILD_RETRY.store(n + 1, Ordering::SeqCst);
                    let f = f2.clone();
                    let t = t2.clone();
                    win::log(&format!("settings: 250ms 后自动重试（第 {} 次）", n + 1));
                    crate::tasks::spawn_later(Duration::from_millis(250), move || {
                        open_settings_win(f, t);
                    });
                }
            }
        }
    });
    if queued.is_err() {
        SETTINGS_BUILDING.store(false, Ordering::SeqCst);
        win::log("settings: run_on_main_thread 失败，已复位建窗标记");
    }
}

#[crate::t::command]
pub(crate) fn open_settings(focus_engine: Option<String>, tab: Option<String>) {
    win::log(&format!(
        "open_settings invoked focus={focus_engine:?} tab={tab:?}"
    ));
    // ⚠ 必须脱开命令调用栈（和 open_app_picker / ocr_start 同一个坑）：
    //   `open_settings_win` 里是 `run_on_main_thread` + `WebviewWindowBuilder::build()`，
    //   而主线程建 WebView2 会**回头等一把本次 invoke 还没释放的锁** —— 直接死锁。
    //   死锁的表现极具迷惑性：设置窗口**被建出来了、尺寸也对，但永远不显示**
    //   （日志停在「settings: building window」，既不成功也不报错）；更糟的是
    //   主线程从此卡死 —— 横条还能被 SetWindowPos 挪动，但 WebView 合成面不再
    //   更新，用户看到的是「再点更多引擎，面板只剩从上到下很少一部分」；
    //   托盘右键也弹不出菜单（shell 要调我们的主线程来显示菜单）。
    //   先回一个空值给前端，真正的建窗在后台线程完成。
    std::thread::spawn(move || open_settings_win(focus_engine, tab));
}

#[crate::t::command]
fn open_data_dir() {
    // 同步命令跑在主线程上；ShellExecute 会阻塞，用 detached 版（起进程即返回）
    let _ = open::that_detached(config::data_dir());
}

/// 是不是备份文件（设置页「备份」页列清单用）。
///
/// 认这些：
///   · `config.auto(时间).QuickAchieve` —— 滚动备份（每次改设置自动留，只留 1 份）；
///   · `config(时间).QuickAchieve` —— 「立即备份」落下的那一份（与云端同名同内容）；
///   · `config.before-webdav(时间).QuickAchieve` —— 云端恢复前的本机快照；
///   · 老名字：`config.json.bak`、`config.before-webdav-*.json`、旧的 quickachieve json。
fn is_backup_file(name: &str) -> bool {
    name == "config.json.bak"
        || config::is_rolling_backup(std::path::Path::new(name))
        || config::is_manual_backup(name)
        || config::is_snapshot(name)
        || (name.ends_with(".json") && name.contains("quickachieve"))
}

/// 「仅保留最近 N 份」清理的范围 = **用户主动做的备份**。
///
/// 不含滚动备份（只有 1 份，删了下次保存会重建）与恢复前快照
/// （`stash_local_config` 自己有"只留 5 份"的规则）—— 它们各有各的保留策略，
/// 被这个按钮顺手清掉只会让"配置损坏自救"和"恢复前留一手"这两条退路消失。
pub(crate) fn is_prunable_backup(name: &str) -> bool {
    config::is_manual_backup(name)
        || (name.ends_with(".json") && name.contains("quickachieve"))
}

/// 本地备份目录 + 备份文件清单（设置页「备份」页显示用）。
///
/// 用户报过「配置到底备份到哪了都不知道」—— 这里把目录、是不是自定义的、
/// 以及目录里现有的备份文件（滚动备份 / WebDAV 同步前快照 / 导出的备份）
/// 一次说清，设置页照着列出来就行。
#[crate::t::command]
async fn backup_info() -> serde_json::Value {
    let (dir, is_custom) = cfg_with(|c| (config::backup_dir_of(c), !c.backup_dir.trim().is_empty()));
    let mut files: Vec<(String, u64, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let name = e
                .file_name()
                .to_string_lossy()
                .to_string();
            if !is_backup_file(&name) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            let mt = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            files.push((name, meta.len(), mt));
        }
    }
    // 新的在前
    files.sort_by_key(|a| std::cmp::Reverse(a.2));
    /* `kind` 让设置页把三类备份分清楚（用户看清单时要能判断"这份是什么"）：
     *   auto     = 滚动备份（每次改设置自动留）
     *   manual   = 立即备份（用户自己点的）
     *   snapshot = 恢复/同步之前留的本机副本
     * v1.4.1 起这三类都**可以直接点着恢复**（`restore_backup_file`）。 */
    let kind_of = |n: &str| -> &'static str {
        if config::is_rolling_backup(std::path::Path::new(n)) {
            "auto"
        } else if config::is_manual_backup(n) {
            "manual"
        } else if config::is_snapshot(n) {
            "snapshot"
        } else {
            "other"
        }
    };
    json!({
        "dir": dir.to_string_lossy(),
        "isCustom": is_custom,
        "configPath": config::config_path().to_string_lossy(),
        "files": files
            .into_iter()
            .map(|(n, s, t)| {
                let kind = kind_of(&n);
                json!({ "name": n, "size": s, "mtime": t, "kind": kind })
            })
            .collect::<Vec<_>>(),
    })
}

/// 选一个本地备份目录（文件夹对话框）。返回空串 = 用户取消。
/// 选完之后由前端 set_setting('backup_dir') 落盘。
#[crate::t::command]
fn pick_backup_dir(app: AppHandle) -> String {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("选一个目录放本地备份")
            .pick_folder();
        let _ = tx.send(
            picked
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        );
    });
    rx.recv_timeout(std::time::Duration::from_secs(120))
        .unwrap_or_default()
}

/// 用资源管理器打开备份目录。
#[crate::t::command]
fn open_backup_dir() {
    let _ = open::that_detached(cfg_with(config::backup_dir_of));
}

/// 清理 N 天前的备份（设置页「清理 7 天前备份」按钮）。
///
/// 用户要求：备份只保留 7 天内的；**但如果删完会一个不剩，就保留不清除** ——
/// 备份本来就少（只有 1 个）、或者手头的备份全都超了 7 天时，宁可留个旧的，
/// 也不能让用户一份备份都没有。删成功了才回报数量，前端照着提示。
#[crate::t::command]
async fn clean_old_backups(days: u64) -> serde_json::Value {
    let dir = cfg_with(config::backup_dir_of);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cutoff = now.saturating_sub(days.saturating_mul(86_400));
    let mut all: Vec<(std::path::PathBuf, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !p.is_file() || !is_backup_file(name) {
                continue;
            }
            let mt = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            all.push((p, mt));
        }
    }
    let total = all.len();
    let stale = all.iter().filter(|x| x.1 < cutoff).count();
    // 兜底保护：总共就一个、或这一删会全部删光 → 一个都不动
    if total <= 1 || stale >= total {
        win::log(&format!(
            "clean_old_backups: 跳过（共 {total} 个备份，超期 {stale} 个，保留不清除）"
        ));
        return json!({ "removed": 0, "kept": total, "skipped": true });
    }
    let mut removed = 0usize;
    let mut freed = 0u64;
    for (p, _) in all.iter().filter(|x| x.1 < cutoff) {
        let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        if std::fs::remove_file(p).is_ok() {
            removed += 1;
            freed += sz;
        }
    }
    win::log(&format!(
        "clean_old_backups: 删了 {removed} 个超期备份，还剩 {} 个",
        total - removed
    ));
    json!({ "removed": removed, "kept": total - removed, "freed": freed, "skipped": false })
}

#[crate::t::command]
fn log_msg(msg: String) {
    win::log(&format!("[js] {}", msg));
}

/// 仅测试用：让设置页把某个控件滚进视口并重新汇报它的屏幕坐标。
///
/// 存在的原因：`getBoundingClientRect()` 给的是**视口坐标**，设置页内容比
/// 视口高、要滚动，控件在滚动区外时量出来的 y 会超出视口高度 —— 外部脚本
/// 按这个坐标注入鼠标就会点到屏幕外（实测点到了任务栏）。所以外部脚本在点
/// 某个控件前先调这个命令，页面会把目标滚到中间再报一次坐标。
#[crate::t::command]
fn ensure_rect(name: String) {
    let _ = app().emit_to("settings", "qs://ensure-rect", name);
}

#[crate::t::command]
fn quit_app() {
    // 走带同步的退出：开了「退出时同步」的话会先把配置推到云端
    quit_with_sync(0);
}

