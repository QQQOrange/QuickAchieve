//! 托盘：菜单构建、刷新、双击打开设置。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`app_locked`, `backup_once`, `backup_summary`, `cfg_snapshot`, `focus_lock_window`, `is_paused`, `ocr_start_flow`, `set_paused`, `wd_opts`, `wd_toast`

use super::*;

/* ================================================================== */
/* 托盘                                                                */
/* ================================================================== */

/// 托盘图标的两套素材。暂停态是灰度 + 淡化的版本，
/// 一眼就能和正常态区分开 —— 不然"怎么今天不弹了"要查半天。
const TRAY_ICON: &[u8] = include_bytes!("../icons/32x32.png");
const TRAY_ICON_PAUSED: &[u8] = include_bytes!("../icons/32x32-paused.png");

/// 按当前暂停状态组装托盘菜单。
///
/// 每次切换都**整份重建**，而不是去改某一项的文案：Tauri 的菜单项文字要拿到
/// 具体的 MenuItem 句柄才能改，而重建一份的成本可以忽略（一个人一天也点不了
/// 几次）。这样代码只有一条路径，不会出现"菜单文案和后端状态对不上"。
fn tray_menu(a: &AppHandle) -> crate::t::Result<crate::t::menu::Menu<crate::t::Wry>> {
    let paused = is_paused();
    let settings_item = MenuItemBuilder::with_id("settings", "设置…").build(a)?;
    let ocr_item = MenuItemBuilder::with_id("ocr", "截图识别文字（Ctrl+Alt+O）").build(a)?;
    let toggle_item = MenuItemBuilder::with_id(
        "toggle",
        if paused {
            "恢复使用"
        } else {
            "暂停使用（开会 / 专注时）"
        },
    )
    .build(a)?;
    let sync_item = MenuItemBuilder::with_id("sync", "立即同步到云端").build(a)?;
    let dir_item = MenuItemBuilder::with_id("dir", "打开配置目录").build(a)?;
    let quit_item = MenuItemBuilder::with_id("quit", "退出 Quick Achieve").build(a)?;
    /* v2.23.41：**版本号 + 日志**。
     *
     * 加版本号：用户报问题时第一句往往就是"我用的是哪个版本"—— 而界面上
     * 只有打开设置才能看到。托盘右键就能看见，省一次来回。
     * 加「打开日志」：排查时让人去 `Quick Achieve data` 里翻 log.txt 成功率很低
     * （便携目录常常不在显眼位置），直接把文件选中打开。
     *
     * 两个都是**禁用态**的纯信息项 / 一次性的打开动作，不会误触。 */
    /* 版本号：菜单底部的一条**纯信息项**。
     *
     * 这个自建菜单层没有 `.enabled(false)`（`MenuItemBuilder` 只有 id/text），
     * 所以给它一个不会被 `on_menu_event` 处理的 id —— 点了什么都不会发生，
     * 但用户在托盘右键就能看见版本号（不用再打开设置去翻）。 */
    let ver_text: &'static str =
        Box::leak(format!("版本 {} · 已就绪", config::VERSION).into_boxed_str());
    let ver_item = MenuItemBuilder::with_id("__version", ver_text).build(a)?;
    let log_item = MenuItemBuilder::with_id("log", "打开日志文件").build(a)?;
    MenuBuilder::new(a)
        // 暂停项紧跟在「设置」后面：它是仅次于"打开设置"的高频操作
        .items(&[
            &settings_item,
            &toggle_item,
            &ocr_item,
            &sync_item,
            &dir_item,
            &log_item,
            &ver_item,
            &quit_item,
        ])
        .build()
}

/// 刷新托盘的图标、悬停提示、菜单（切换暂停状态后调）
pub(crate) fn refresh_tray(a: &AppHandle) {
    let Some(tray) = a.tray_by_id("qs-tray") else {
        win::log("refresh_tray: 找不到托盘，跳过");
        return;
    };
    let paused = is_paused();
    if let Ok(menu) = tray_menu(a) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = tray.set_tooltip(Some(if paused {
        "Quick Achieve —— 已暂停（选中文字不会弹条）"
    } else {
        "Quick Achieve —— 选中文字即可搜索"
    }));
    let bytes: &[u8] = if paused { TRAY_ICON_PAUSED } else { TRAY_ICON };
    if let Ok(icon) = crate::t::image::Image::from_bytes(bytes) {
        let _ = tray.set_icon(Some(icon));
    }
}

/* ---------------- 托盘图标：双击打开设置 ---------------- */
/* 用户 2026-10-23 原话：「添加一个逻辑，双击托盘上的图标，打开设置」。
 *
 * # 为什么不只等 `TrayIconEvent::DoubleClick`
 *
 *   tray-icon 0.25 给托盘消息窗注册的窗口类**没有 CS_DBLCLKS**
 *   （WNDCLASSW 是 `..zeroed()` 出来的，style = 0）。而 WM_LBUTTONDBLCLK 是
 *   系统按**窗口类样式**决定发不发的消息 —— 没这一位，原生双击事件在 Windows
 *   上很可能一次都不会来。只写那一条分支的话，表现就是"双击毫无反应"，
 *   而且没有任何日志（事件根本没到）。
 *
 *   所以两条路都留着：
 *     · 原生 `DoubleClick` 来了就开（将来 tray-icon 补了样式也一样对）；
 *     · 没来就按「两次左键抬起落在系统双击时限内」自己判一次
 *       （时限取 GetDoubleClickTime，用户改过双击速度也跟得上）。
 *
 * # 单击不再打开设置
 *
 *   托盘就在时钟旁边，误点一下弹出一个设置窗太容易了（用户对"误触发"
 *   一向敏感，本版前半段修的就是这个）。现在进设置只有两条**明确**的路：
 *   **双击图标**，或右键菜单里的「设置…」。
 *
 *   ⚠ 早先加"左键单击＝设置"是为了留一条**不依赖右键菜单**的入口（主线程被
 *     建窗死锁卡住时右键菜单弹不出来）。这条兜底现在由双击承担 —— 它同样
 *     脱开事件栈、在后台线程建窗，和菜单那条路完全独立。
 */
static TRAY_LAST_UP: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);
static TRAY_LAST_OPEN: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);

/// 纯判定：上一次左键抬起在 `limit` 之内 → 这一次算双击。
///
/// 抽成纯函数只是为了**能单测**：真机上的托盘点击没法在测试里复现，
/// 而这段的边界（第一次不算、超时不算）恰恰是最容易写错的地方。
pub(crate) fn tray_double_click_at(
    prev: Option<std::time::Instant>,
    now: std::time::Instant,
    limit: Duration,
) -> bool {
    matches!(prev, Some(t) if now.duration_since(t) <= limit)
}

/// 记一次左键抬起，返回「这一次构成双击吗」。
fn tray_is_double_click() -> bool {
    let now = std::time::Instant::now();
    let limit = Duration::from_millis(win::double_click_ms() as u64);
    let mut g = match TRAY_LAST_UP.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let dbl = tray_double_click_at(*g, now, limit);
    /* 留一行日志：双击这种手势最怕"没反应且查不到"。事件到底有没有到、
     * 判成了单击还是双击，翻日志一眼就知道（只在点托盘时才会打，不刷屏）。 */
    win::log(&format!(
        "tray: 左键抬起（时限 {}ms）→ {}",
        limit.as_millis(),
        if dbl { "判为双击，开设置" } else { "单击，不动作" }
    ));
    /* 成对即消耗：连点三下应该是「一次双击 + 一次新的开始」，不能算成两次双击
     * （否则连点几下会反复去建窗）。 */
    *g = if dbl { None } else { Some(now) };
    dbl
}

/// 打开设置窗口。同一个手势可能被两条路各触发一次（原生 DBLCLK + 自己判的），
/// 500ms 内只放一次 —— 那点时间里建两次窗纯属给自己添乱。
fn tray_open_settings() {
    win::log("tray: 打开设置（双击 / 菜单）");
    let now = std::time::Instant::now();
    {
        let mut g = match TRAY_LAST_OPEN.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if matches!(*g, Some(t) if now.duration_since(t) < Duration::from_millis(500)) {
            return;
        }
        *g = Some(now);
    }
    // 脱开事件回调栈建窗（同 open_settings 的理由：主线程里就地 build 会死锁）
    let _ = std::thread::spawn(|| open_settings_win(None, None));
}

pub(crate) fn build_tray(a: &AppHandle) -> crate::t::Result<()> {
    let menu = tray_menu(a)?;
    let icon = crate::t::image::Image::from_bytes(TRAY_ICON)?;

    TrayIconBuilder::with_id("qs-tray")
        .icon(icon)
        .tooltip("Quick Achieve —— 选中文字即可搜索（双击图标＝设置，右键＝菜单）")
        .menu(&menu)
        .show_menu_on_left_click(false)
        /* 双击图标 = 打开设置窗口（2026-10-23 用户要求）。
         *
         * 为什么要自己判双击、为什么不响应单击：见上面 TRAY_LAST_UP 那段注释。
         * 一句话：这个窗口类没有 CS_DBLCLKS，原生的 DoubleClick 可能永远不来，
         * 所以「两次左键抬起在双击时限内」这条自己兜；单击则故意什么都不做 ——
         * 托盘挨着时钟，误点一下就弹出设置窗的体验很差。 */
        .on_tray_icon_event(|_tray, event| {
            use crate::t::tray::{MouseButton, MouseButtonState, TrayIconEvent};
            match event {
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => tray_open_settings(),
                /* 每一次左键抬起都记一笔；**两次落在系统双击时限内**才当成双击。
                 * 判定写成 match guard（clippy 的 collapsible_match 也是这个意思）：
                 * 它只在"左键抬起"匹配上之后才求值，正好是一次点击一次判定。 */
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } if tray_is_double_click() => tray_open_settings(),
                _ => {}
            }
        })
        .on_menu_event(|a, e| match e.id().as_ref() {
            // ⚠ 建窗/弹窗类一律脱开本次调用栈（理由见 open_settings 注释：
            //   主线程里就地 build() 建 WebView2 会等一把没释放的锁 → 死锁）。
            "settings" => tray_open_settings(),
            "toggle" => set_paused(a, !is_paused()),
            "ocr" => {
                let _ = std::thread::spawn(|| ocr_start_flow(None));
            }
            "sync" => {
                // v1.5.13：未解锁不许同步（它会读配置、写备份、可能恢复配置）
                if app_locked() {
                    focus_lock_window();
                    return;
                }
                let cfg = cfg_snapshot();
                if !wd_opts(&cfg, 15).ready() {
                    wd_toast("还没配置 WebDAV，先在设置里填一下");
                    return;
                }
                /* ⚠ 托盘这条也要抢 `SYNC_BUSY`。
                 *
                 * 设置页的上传/恢复/删除/清理都抢了这把锁，唯独托盘菜单的
                 * 「立即同步」原来直接 `spawn(backup_once)` 裸跑 —— 两边同时
                 * 进来就会有两个线程同时写本地备份目录、同时 `mark_backup_done`，
                 * 轻则云端多出一份同名不同时间的文件，重则刚恢复的配置被
                 * 另一次上传覆盖。 */
                std::thread::spawn(move || {
                    let Some(_guard) = SyncGuard::acquire() else {
                        wd_toast("上一次云操作还没结束，稍等一下再点");
                        return;
                    };
                    match backup_once(&cfg_snapshot(), 15) {
                        Ok(r) => wd_toast(backup_summary(&r)),
                        Err(e) => wd_toast(format!("同步失败：{e}")),
                    }
                });
            }
            "dir" => {
                // ⚠ 托盘回调在主线程上，ShellExecute 不能在这里等
                let _ = open::that_detached(config::data_dir());
            }
            /* v2.23.41：「打开日志文件」——直接选中 log.txt。
             * 日志不存在时退回打开数据目录（第一次启动、日志还没落盘时）。
             * 同样脱开主线程，`explorer /select,` 要起进程。 */
            "log" => {
                let log = config::data_dir().join("log.txt");
                std::thread::spawn(move || {
                    if log.is_file() {
                        let _ = std::process::Command::new("explorer")
                            .arg(format!("/select,{}", log.display()))
                            .spawn();
                    } else {
                        let _ = open::that_detached(config::data_dir());
                    }
                });
            }
            // 版本号那条是纯信息项：不绑任何行为（点了什么都不做）
            "__version" => {}
            "quit" => quit_with_sync(0),
            _ => {}
        })
        .build(a)?;
    Ok(())
}

