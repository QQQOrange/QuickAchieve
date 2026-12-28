//! 自动更新命令层：检查、下载安装、重启、GitHub token 校验。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`APP`, `MAX_BACKUP_BYTES`, `app`, `app_locked`, `cfg_with`, `exit_sync_if_needed`, `img_temp_cleanup`, `restore_from_text`, `shutdown_common`, `stash_before_restore`, `wd_toast`, `wv_args`

use super::*;

/* ================================================================== */
/* v1.2.0：自动更新                                                     */
/* ================================================================== */

/// 更新互斥：同一时刻只允许一个"查 / 下 / 装"在跑。
///
/// 同 `SYNC_BUSY` 的理由与写法：用户连点「检查更新」、或者一边下着一边又点，
/// 两个线程同时写同一个 `QuickAchieve.exe.new` 会互相踩。
struct UpdateGuard;

pub(crate) static UPDATE_BUSY: AtomicBool = AtomicBool::new(false);

impl UpdateGuard {
    fn acquire() -> Option<UpdateGuard> {
        if UPDATE_BUSY.swap(true, Ordering::SeqCst) {
            None
        } else {
            Some(UpdateGuard)
        }
    }
}
impl Drop for UpdateGuard {
    fn drop(&mut self) {
        UPDATE_BUSY.store(false, Ordering::SeqCst);
    }
}

/// 最近一次检查到的"有新版"结果（前端问 `update_pending` 时给它）。
///
/// 为什么要存下来：启动时那次检查是**后台**做的，等它回来时用户可能还没打开
/// 设置页。存一份状态，前端打开「关于」页就能看到"有新版 vX.Y.Z"，
/// 而不是错过那个瞬时事件。
static UPDATE_PENDING: std::sync::Mutex<Option<update::UpdateInfo>> =
    std::sync::Mutex::new(None);

/// 拼一次「有新版」的载荷（`qs://update` 事件与 `update_pending` **共用**）。
///
/// 抽成纯函数是为了让口径能被测试钉住：`can_auto` 由调用方传进来，
/// 单测可以直接构造"检查时用了令牌、但现在没令牌"这种矛盾场景。
///
/// `can_auto` = 现在能不能在程序内自动下载（见 [`update::can_auto_download`]）。
/// **绝不能**填 `info.authed`：那是"检查那一刻用没用上令牌"，
/// 而启动时那次自动检查的结果会一直躺在 `UPDATE_PENDING` 里，
/// 用户填/清令牌却发生在它之后（详见 `update::can_auto_download` 的注释）。
pub(crate) fn update_payload(
    info: &update::UpdateInfo,
    manual: bool,
    can_auto: bool,
) -> serde_json::Value {
    serde_json::json!({
        "version": info.version,
        "tag": info.tag,
        "newer": info.newer,
        "current": info.current,
        "notes": info.notes,
        "size": info.size,
        "page": info.page,
        /* 直接下载地址（没令牌时前端把它显示出来，让用户点去浏览器）。 */
        "url": info.url,
        /* 这次检查**实际**用没用上令牌 —— 只用于解释"为什么令牌没生效"。 */
        "authed": info.authed,
        /* 现在能不能在程序内自动下载 —— 界面按钮只认这一个。 */
        "canAuto": can_auto,
        "authWarning": info.auth_warning,
        "manual": manual,
    })
}

/// 把一次检查结果推给设置页（`qs://update`）。
///
/// `manual = true` 时即使没有新版也要发（用户手动点的，必须给回话）。
///
/// 检测更新只有两条路 —— 启动后自动一次（`auto_check_on_start`）、
/// 手动点一次（`update_check`）—— 两条都从这里出去，所以
/// "没令牌不许自动下载"只需要在 [`update_payload`] 里判一次。
fn emit_update(info: &update::UpdateInfo, manual: bool) {
    let payload = update_payload(info, manual, update::can_auto_download());
    let Some(a) = APP.get() else { return };
    let _ = a.emit_to("settings", "qs://update", payload.clone());
    /* v1.5.13：发现新版就**弹窗**（用户要求：「启动时检测是否存在新版本，
     * 若有则弹窗提示用户可更新」）。
     *
     * 以前只推给设置页 —— 用户没开设置页的话，那条事件压根没有接收方，
     * 表现就是"检查到了，但没人告诉我"。现在多一个独立窗口（update.html），
     * 它也收同一条事件。
     *
     * 手动检查时不弹：用户此刻正看着设置页「关于」里那一块，再弹一个同样的
     * 窗口是重复打扰（设置页那条路本身已经能下载/重启）。 */
    if info.newer && !manual && !app_locked() {
        let _ = a.emit_to("update", "qs://update", payload);
        show_update_window(a);
    }
}

/// 弹出（或唤到前面）更新窗口。
///
/// 窗口**要在任务栏里看得见**（用户明确要求）—— 下载可能要好几分钟，用户会
/// 切去干别的，得能从任务栏点回来。所以 `skip_taskbar(false)`，并且**不**
/// always-on-top（浮在所有窗口上会很烦），只在弹出那一刻抢一次焦点。
fn show_update_window(a: &AppHandle) {
    let a2 = a.clone();
    /* ⚠ 建窗必须**脱开命令调用栈**（和 `open_trans_window` 同一个坑）。
     *   `run_on_main_thread` 在主线程上会**内联执行**闭包（wry `send_user_message`
     *   主线程分支直接调 `handle_user_message`，不排队），于是 `build()` 跑在
     *   调用方栈里 → 死锁。当前调用方（`auto_check_on_start` / `update_check`）
     *   恰好都在 spawn 线程里，所以还没触发；但**任何新的调用方**都可能踩中，
     *   这里统一加保护，不要去掉。 */
    std::thread::spawn(move || {
        let a3 = a2.clone();
        let _ = a2.run_on_main_thread(move || {
            if let Some(w) = a3.get_webview_window("update") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
                return;
            }
            let mut b = WebviewWindowBuilder::new(&a3, "update", WebviewUrl::App("update.html".into()))
            .title(if cfg_with(|c| c.ui_lang == "en") {
                "Quick Achieve Update"
            } else {
                "Quick Achieve 更新"
            })
            .inner_size(520.0, 400.0)
            .min_inner_size(460.0, 340.0)
            .resizable(true)
            .center()
            .skip_taskbar(false)
            .decorations(false)
            .visible(false)
            .background_color(crate::t::window::Color(23, 24, 28, 255));
            let wa = wv_args();
            if !wa.is_empty() {
                b = b.additional_browser_args(&wa);
            }
            match b.build() {
                Ok(w) => {
                    win::log("update: 窗口已建");
                    let w2 = w.clone();
                    crate::tasks::spawn_later(Duration::from_millis(180), move || {
                        let _ = w2.show();
                        let _ = w2.set_focus();
                    });
                }
                Err(e) => win::log(&format!("update: 建窗失败 {e}")),
            }
        });
    });
}

/// 「取消下载」按钮。
///
/// 只置一个标志，真正的收尾在下载线程里（见 `update::request_cancel`）——
/// 这里如果直接杀线程，`QuickAchieve.exe.new` 会停在半截且文件句柄没释放，
/// 下一次续传反而更容易写坏。
#[crate::t::command]
fn update_cancel() {
    win::log("update: 用户点了取消");
    update::request_cancel();
}

/// 关闭更新窗口（页面上的 × 调它）。
///
/// 下载中关窗 = 同时取消下载：窗口没了，进度和取消按钮也就没了，留着后台继续下
/// 只会让用户下次打开看到一个"凭空完成"的状态。 */
#[crate::t::command]
fn update_close_window() {
    if update::can_auto_download() && UPDATE_PENDING.lock().map(|g| g.is_some()).unwrap_or(false) {
        // 只有在"确实可能正在下"的时候才顺手取消；没下的时候这个标志无副作用
        update::request_cancel();
    }
    if let Some(a) = APP.get() {
        if let Some(w) = a.get_webview_window("update") {
            let _ = w.close();
        }
    }
}

/// 查一次更新并把结果广播出去。
///
/// `manual`：用户主动点「检查更新」→ 无论结果如何都要说话；
///          自动（启动时）→ 只有"确实有新版"才推事件（没新版就什么都不发生，
///          这正是用户要求的「如果是最新版，那就什么都不发生」）。
fn do_check_update(manual: bool) {
    let Some(_guard) = UpdateGuard::acquire() else {
        if manual {
            let _ = APP.get().map(|a| {
                a.emit_to("settings", "qs://toast", "正在检查更新，稍等一下…")
            });
        }
        return;
    };
    let current = config::VERSION;
    match update::check(current) {
        Ok(info) => {
            win::log(&format!(
                "update: 检查完成 —— 远端 {}，当前 {current}，有新版={}，用令牌={}",
                info.tag, info.newer, info.authed
            ));
            /* 令牌有问题（过期 / 没权限）时后端已经自动降级成匿名请求了，
             * 这里把原因说给用户听 —— 否则"填了令牌但没生效"完全无迹可寻。 */
            if let Some(w) = &info.auth_warning {
                win::log(&format!("update: 令牌提示 —— {w}"));
                if manual {
                    let _ = APP.get()
                        .map(|a| a.emit_to("settings", "qs://toast", w.clone()));
                }
            }
            if info.newer {
                if let Ok(mut g) = UPDATE_PENDING.lock() {
                    *g = Some(info.clone());
                }
                emit_update(&info, manual);
            } else {
                if let Ok(mut g) = UPDATE_PENDING.lock() {
                    *g = None;
                }
                if manual {
                    emit_update(&info, true);
                }
            }
        }
        Err(e) => {
            win::log(&format!("update: 检查失败 {e}"));
            if manual {
                let _ = APP.get()
                    .map(|a| a.emit_to("settings", "qs://toast", format!("检查更新失败：{e}")));
            }
        }
    }
}

/// 启动时的那一次（后台，等一会儿再查，别和窗口/钩子抢启动）。
pub(crate) fn auto_check_on_start() {
    // v1.5.13：还锁着就不查 —— 等用户输对密码，由 post_unlock_startup() 补这一枪。
    if app_locked() {
        win::log("update: 未解锁，启动检查推迟到解锁之后");
        return;
    }
    // 用户在设置里取消勾选 → **彻底不检测**（不发任何网络请求）
    if !cfg_with(|c| c.auto_update) {
        win::log("update: 自动更新开关关着，跳过启动检查");
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(8));
        do_check_update(false);
    });
}

/// 「检查更新」按钮。**手动动作不受自动更新开关限制** ——
/// 用户明确要求"检查更新就是点击检查之后，来看是否有更新版"。
#[crate::t::command]
fn update_check() {
    std::thread::spawn(|| do_check_update(true));
}

/// 前端打开「关于」页时问一句"现在有没有待装的新版"。
///
/// ⚠ 这**不是**第三种检测：不联网、不调 GitHub，只是把启动时那次自动检查
/// 存下来的结果读出来（否则那次结果会随着"设置页还没打开"白白丢掉）。
/// 里面的 `canAuto` 仍然**现算**，理由见 [`update::can_auto_download`]。
#[crate::t::command]
fn update_pending() -> serde_json::Value {
    let g = match UPDATE_PENDING.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    match g.as_ref() {
        Some(i) => {
            let mut v = update_payload(i, false, update::can_auto_download());
            // 前端靠 has 判断"有没有待装的"，补上这一个键
            v["has"] = serde_json::Value::Bool(true);
            v
        }
        None => serde_json::json!({ "has": false }),
    }
}

/// 「验证」按钮：拿输入框里这串令牌去问一次 GitHub。
///
/// **不落盘、不查更新** —— 用户可能只是想确认这串东西能不能用。
/// 成功时把账号名与额度回给前端显示；失败时回一句人话（`Err` 走 invoke 的
/// reject，前端直接摆到状态行）。
///
/// ⚠ 日志里只写结果，**不写令牌**（凭据不进日志）。
/* v3.0.9：改成 `async` —— 内部 `update::verify_token` 是同步 `ureq` 请求，
 * 最长 15 秒（`update::agent()` 的 timeout）。同步命令跑在主线程上，这 15 秒
 * 里界面完全冻住（就是 v2.23.13 修过的那类问题，只是当时漏了这条）。
 * `async` 命令会被 `run_ipc` 丢到工作线程，主线程立刻返回，验证结果通过
 * Promise 回给前端。 */
#[crate::t::command]
async fn verify_github_token(token: String) -> Result<update::TokenCheck, String> {
    match update::verify_token(&token) {
        Ok(info) => {
            win::log(&format!(
                "update: 令牌验证通过（账号 {}，额度 {}/小时）",
                info.login, info.limit
            ));
            Ok(info)
        }
        Err(e) => {
            win::log(&format!("update: 令牌验证失败 —— {e}"));
            Err(e)
        }
    }
}

/// 当前 GitHub 接口额度的用量：给令牌输入框下面那行「已用 X 次 / 共 Y 次」。
///
/// # 为什么走 `/rate_limit` 而不是复用「验证」
///
/// 「验证」打的是 `/user`，那是要**计入额度**的。设置页每开一次就烧一次配额，
/// 攒起来也是钱；而 `/rate_limit` 按 GitHub 的规定**不计入额度**，
/// 所以它可以常驻、可以频繁刷新。
///
/// 返回 `{ok, authed, limit, remaining, used, reset}`。
/// 失败时 `{ok:false, error}` —— 前端据此把这一行藏起来（离线时不该留一句
/// 可能过期的数字在那儿）。
/* v3.0.9：同上 —— 设置页一打开就调它，同步 `ureq` 最长 15 秒会冻住界面；
 * 改成 async 让它在工作线程里跑（前端已有 60s 节流，不会打爆）。 */
#[crate::t::command]
async fn github_rate_state() -> serde_json::Value {
    match update::rate_state() {
        Ok(s) => {
            /* 只记数字，不记令牌 —— 这一行每次设置页打开都会打，日志不能带凭据。 */
            win::log(&format!(
                "update: 额度 {}/{}（{}）",
                s.used(),
                s.limit,
                if s.authed { "带令牌" } else { "匿名" }
            ));
            serde_json::json!({
                "ok": true,
                "authed": s.authed,
                "limit": s.limit,
                "remaining": s.remaining,
                "used": s.used(),
                "reset": s.reset,
            })
        }
        Err(e) => {
            win::log(&format!("update: 查额度失败 —— {e}"));
            serde_json::json!({ "ok": false, "error": e })
        }
    }
}

/// 「下载并安装」：在程序内下好 → 校验 → 替换旧程序。
///
/// 进度通过 `qs://update-progress` 推给设置页（`(已下, 总)`）。
/// 成功后**不自动退出**：把决定权交给用户（页面上出现"立即重启"按钮），
/// 免得他正开着 OCR 结果窗或没保存的收藏就被程序自己关掉。
#[crate::t::command]
async fn update_install() {
    std::thread::spawn(|| {
        let Some(_guard) = UpdateGuard::acquire() else {
            wd_toast("正在下载更新，稍等一下…");
            return;
        };
        let info = {
            let g = match UPDATE_PENDING.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            match g.as_ref() {
                Some(i) => i.clone(),
                None => {
                    wd_toast("没有待安装的新版本，先点「检查更新」");
                    return;
                }
            }
        };
        /* v1.5.7 / 用户 2026-10-24：「没填令牌时只提示有新版本、不自动下载」。
         *
         * 界面已经按 `canAuto` 把按钮换成了"去网页下载"，但后端必须再拦一道 ——
         * 旧页面缓存、探针、或者用户点得太快都可能绕过界面判断。
         *
         * ⚠ 这里**现算**配置，不看 `info.authed`：那是"检查那一刻"的结论，
         *   而启动时那次自动检查可能发生在用户填令牌之前。照抄旧结论会把
         *   刚填好令牌的人挡在门外（反而更难理解）。 */
        if !update::can_auto_download() {
            win::log("update: 没有 GitHub 令牌，按口径不自动下载（只提示 + 给链接）");
            wd_toast("没填 GitHub 令牌，只提示不自动下载 —— 点下面的下载链接去浏览器装");
            return;
        }
        /* v1.5.13：取消标志清零必须在**下载开始之前**。
         * 上一轮被取消过的话它还是 true，不清就会"一点下载立刻取消"。 */
        update::clear_cancel();
        win::log(&format!("update: 开始下载 {}", info.url));
        let app = APP.get().cloned();
        let mut last_emit = std::time::Instant::now();
        let r = update::download(&info, &mut |done, total| {
            /* 进度事件节流到 ~8 次/秒：下载可能几十 MB，每条都发 IPC 会让
             * WebView 一直忙着重绘进度条，反而卡。 */
            if last_emit.elapsed().as_millis() < 120 && done < total {
                return;
            }
            last_emit = std::time::Instant::now();
            if let Some(a) = &app {
                let payload = serde_json::json!({ "done": done, "total": total });
                /* v1.5.13：设置页的「关于」和独立的更新窗口都可能在看着这次下载，
                 * 两边都要喂 —— 只发一个的话，另一个永远停在"正在下载…"的初态。 */
                let _ = a.emit_to("settings", "qs://update-progress", payload.clone());
                let _ = a.emit_to("update", "qs://update-progress", payload);
            }
        });
        let new_path = match r {
            Ok(p) => p,
            Err(e) => {
                /* 取消和失败必须分开报：取消是**用户自己干的**，不该弹"下载失败"，
                 * 也不该把主按钮切成"去浏览器下载"那种兜底态 —— 他要的是"我点了
                 * 取消，所以停了"。 */
                let cancelled = e.contains("已取消");
                if let Some(a) = &app {
                    let ev = if cancelled {
                        "qs://update-cancelled"
                    } else {
                        "qs://update-failed"
                    };
                    let _ = a.emit_to("settings", ev, e.clone());
                    let _ = a.emit_to("update", ev, e);
                }
                win::log(if cancelled {
                    "update: 已按用户要求取消"
                } else {
                    "update: 下载失败"
                });
                return;
            }
        };
        win::log(&format!("update: 下载完成 {}", new_path.display()));
        match update::apply_update() {
            Ok(_) => {
                if let Some(a) = &app {
                    let _ = a.emit_to("settings", "qs://update-done", info.version.clone());
                    let _ = a.emit_to("update", "qs://update-done", info.version.clone());
                }
                win::log("update: 替换完成，等用户重启");
            }
            Err(e) => {
                if let Some(a) = &app {
                    let _ = a.emit_to("settings", "qs://update-failed", e.clone());
                    let _ = a.emit_to("update", "qs://update-failed", e);
                }
                win::log("update: 替换失败");
            }
        }
    });
}

/// 「立即重启」：退出当前进程并拉起新的那份 exe。
///
/// 用 `CreateProcess` 而不是 `open::that`：后者会走 shell 关联，
/// 可能被"以管理员运行"的 UAC 拦一道、还可能因为路径里有空格出岔子。
/// 这里直接起自己（同目录、同权限），最直。
///
/// # ⚠ 必须给新进程带 `QS_TAKEOVER=1`（v1.3.0 修的真 bug）
///
/// 顺序是「先拉起新进程 → 再退出自己」，所以新进程起来的那一刻**老进程
/// 还没有退出、单实例互斥体还被占着**。不带标记的话，新进程会在
/// `already_running()` 里判定"已有一个在跑"、**立刻 exit(0) 自杀** ——
/// 于是用户点了「立即重启」，两边都退出，程序**整个消失**。
///
/// 带上 `QS_TAKEOVER=1` 之后，新进程会**等老进程释放互斥体**再继续
/// （见 `win::already_running` 的说明），这才是一次正确的交班。
/* v3.0.9：改成 `async` —— 实现里为「退出前云同步」会在主线程上
 * `rx.recv_timeout(6s)`，最坏冻住界面 6 秒。搬到工作线程后，等待只影响
 * 这一个后台线程；`app().exit()` 自身是线程安全的（投递 HostEvent::Exit
 * 并叫醒主循环）。 */
#[crate::t::command]
pub(crate) async fn update_restart() {
    update_restart_impl()
}

/// 真正的重启逻辑。命令壳（async）与 `binwatch` 的自动交班共用这一份。
pub(crate) fn update_restart_impl() {
    match std::env::current_exe() {
        Ok(exe) => {
            win::log(&format!("update: 重启到 {}", exe.display()));
            // 先把该收的收了（临时图、云同步按设置），再拉新进程
            img_temp_cleanup();
            if cfg_with(|c| c.webdav_on_exit && !c.webdav_url.trim().is_empty()) {
                let (tx, rx) = std::sync::mpsc::channel::<()>();
                std::thread::spawn(move || {
                    exit_sync_if_needed();
                    let _ = tx.send(());
                });
                let _ = rx.recv_timeout(Duration::from_secs(6));
            }
            let dir = exe.parent().map(|p| p.to_path_buf());
            let mut cmd = std::process::Command::new(&exe);
            if let Some(d) = dir {
                cmd.current_dir(d);
            }
            /* ⚠⚠ 关键：告诉新进程"你是来接手单实例的，别因为互斥体被占就自杀"。
             *   漏了这一行 = 点重启后程序整个消失（这个 bug 我引入过）。 */
            cmd.env("QS_TAKEOVER", "1");
            /* v3.0.3：这条路径**不走 `shutdown_common`**，所以要自己把排队中的
             * 配置快照写掉 —— 否则用户刚改完设置就点「更新并重启」，最后那一下
             * 改动会跟着旧进程一起没了。放在 spawn **之前**：新进程起来第一件事
             * 就是读 config.json。 */
            crate::config::flush_saves();
            match cmd.spawn() {
                Ok(_) => {
                    /* 新进程已经拉起来了，再把旧托盘图标摘掉。放在 spawn 成功
                     * 之后：启动失败时用户还要继续用这一份，图标不能先没。 */
                    crate::trayhost::remove();
                    /* v2.23.119：临时 WebView2 缓存退出即清（这条路径没走
                     * `shutdown_common`，单独补一次）。 */
                    crate::config::cleanup_ephemeral_webview_on_exit();
                    app().exit(0);
                }
                Err(e) => {
                    // 起不来就**别退出** —— 否则用户手上一个程序都没有了
                    wd_toast(format!(
                        "重启失败：{e} —— 请手动关掉本程序再打开（新版已经装好了）"
                    ));
                }
            }
        }
        Err(e) => wd_toast(format!("取不到程序路径：{e}")),
    }
}

/// 「关于」页那颗 GitHub 按钮：用系统默认浏览器打开仓库主页。
#[crate::t::command]
fn open_repo_page() {
    let url = update::REPO_URL;
    win::log(&format!("open_repo_page: {url}"));
    // open::that 在 Windows 上就是 ShellExecuteW，冷启动会阻塞几百毫秒，
    // 所以丢后台线程（同 spawn_open_links 的理由）。
    std::thread::spawn(move || {
        let _ = open::that(url);
    });
}

/// 所有「用户主动退出」的入口都走这里：先把该同步的同步掉，再退。
pub(crate) fn quit_with_sync(code: i32) {
    /* ⚠ 退出链路上有两处会同步等待外部组件：
     *   · `trayhost::remove()` → `Shell_NotifyIconW`，Explorer 卡死时会等；
     *   · 退出同步 → 网络 I/O（最长 5 秒）。
     *
     * watchdog **只覆盖清理阶段**（临时图 + 托盘），不覆盖 WebDAV 同步：
     * 以前统一给 3 秒，网络稍慢就把 5 秒的上传提前砍断，云端备份静默丢失。
     * 同步线程结束、进入 `app().exit()` 之后，那里还有自己的 3 秒硬退兜底。 */
    let cleanup_done = std::sync::Arc::new(AtomicBool::new(false));
    let done = cleanup_done.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        if !done.load(Ordering::SeqCst) {
            win::log_sync("quit: 5s 内未完成托盘/临时文件清理，强制结束进程");
            std::process::exit(code);
        }
    });
    shutdown_common();
    cleanup_done.store(true, Ordering::SeqCst);
    if cfg_with(|c| c.webdav_on_exit && !c.webdav_url.trim().is_empty()) {
        std::thread::spawn(move || {
            exit_sync_if_needed();
            app().exit(code);
        });
        return;
    }
    app().exit(code);
}

/// 载入之前导出的配置备份。
#[crate::t::command]
fn import_config(app: AppHandle) {
    win::log("import_config");
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("载入 Quick Achieve 配置")
            // 新格式导出是 .QuickAchieve（见 export_config），老的 .json 也得能选
            .add_filter("QuickAchieve 备份", &["QuickAchieve", "json"])
            .pick_file();
        let Some(p) = picked else {
            win::log("import_config: cancelled");
            return;
        };
        /* v3.0.9：对话框选完文件之后，**读盘 + 恢复全部挪到后台线程**。
         * 以前这一整段（metadata + read_to_string 最多 32MB + Argon2id 解密
         * + 写盘 + 自启项 + broadcast）都跑在主线程上 —— 挑一份大备份就是
         * 肉眼可见的整窗冻住。rfd 对话框必须在主线程，剩下的不必。 */
        std::thread::spawn(move || import_config_from_path(p));
    });
}

fn import_config_from_path(p: std::path::PathBuf) {
    let toast = |s: &str| {
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", s.to_string()));
    };
    // 体积上限：**读之前**就看大小。选错文件（视频/镜像当备份选进来）时
    // 等 read_to_string 把它整个拖进内存再拒绝就晚了 —— 轻则卡住几秒，
    // 重则直接 OOM。收藏夹塞满压缩图也就几 MB，32MB 对正常备份绰绰有余。
    match std::fs::metadata(&p) {
        Ok(m) if m.len() > MAX_BACKUP_BYTES => {
            win::log(&format!(
                "import_config: {} 有 {:.1}MB，超过上限，拒绝",
                p.display(),
                m.len() as f64 / 1048576.0
            ));
            toast("备份文件超过 32MB，确认选对文件了吗");
            return;
        }
        _ => {}
    }
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) => {
            win::log(&format!("import_config read failed: {e}"));
            toast("文件读不出来");
            return;
        }
    };
    // 先留一手：这份备份要整份覆盖当前配置
    stash_before_restore(&format!("导入 {}", p.display()));
    match restore_from_text(&text) {
        Ok(note) => {
            win::log("import_config done");
            toast(&format!("配置已载入{note}"));
        }
        Err(e) => {
            win::log(&format!("import_config failed: {e}"));
            toast(&e);
        }
    }
}

/// 抓取前台程序名：调用方点完按钮后有 5 秒时间切到目标软件。
///
/// 故意做成「先返回、晚点再推事件」而不是阻塞 5 秒 —— Tauri 的同步命令跑在主线程上，
/// 在那儿 sleep 会把整个软件（包括横条）一起冻住。
///
/// ⚠ 这条命令**目前没有调用方**（r55 审视时确认：设置页既不发 `qs://grabbed`
///    的订阅、也没有入口点它）。留着是因为「加外部软件」那个流程以后很可能
///    要用回它 —— 与其每用一次重写一遍（还要重新趟主线程/异步那个坑），
///    不如让这份实现和注释在这儿待命。真要删的那天，连着下面那行注册一起删。
#[crate::t::command]
fn grab_foreground_app() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(5000));
        let exe = win::foreground_exe().unwrap_or_default();
        win::log(&format!("grab_foreground_app -> {exe:?}"));
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://grabbed", exe));
    });
}

