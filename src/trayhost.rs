//! 托盘图标宿主实现（Win32 `Shell_NotifyIcon`）。
//!
//! Tauri 自带托盘，换掉框架之后这块要自己写。做法是标准的 Windows 套路：
//!
//!   · 建一个**消息窗口**（`HWND_MESSAGE`），它的 WndProc 收托盘回调；
//!   · `Shell_NotifyIconW` 把图标挂到通知区，回调消息指向上面的窗口；
//!   · 右键 → `CreatePopupMenu` + `TrackPopupMenu`，选中的项走 `WM_COMMAND`；
//!   · 图标由 PNG 解码成 HICON（`image` 已有，不额外引 WIC）。
//!
//! 回调闭包存在全局表里：它们是 `Send + Sync` 的，WndProc 里取出来直接调。

use std::sync::{Arc, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, GetCursorPos, PostMessageW, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    TPM_RIGHTBUTTON, WM_APP, WM_COMMAND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
    WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;

pub struct TrayDef {
    /// 给调用方按名字区分多个托盘图标（本文件内部不读，故 allow）
    #[expect(dead_code)]
    pub id: String,
    pub tip: String,
    /// (菜单 id, 文案, 是否勾选)。文案为 "-" 表示分隔线。
    pub items: Vec<(String, String, bool)>,
}

/* 回调用 `Arc` 而不是 `Box`：wndproc 里必须**先复制一份、放掉 SLOT 锁，再调用**。
 *
 * 为什么（曾经踩过的形状）：托盘菜单的回调最终会走 main.rs 的 refresh_tray →
 * `tray.set_menu()/set_tooltip()/set_icon()` → 又回来 `SLOT.lock()`。
 * `std::sync::Mutex` 不可重入（Windows 上是 SRWLOCK），同一个线程二次加锁
 * 必然死锁 —— 而这里正是**主线程**（tao 事件循环 + 这个托盘窗口的属主），
 * 一锁死就是整个程序不再响应、托盘菜单也弹不出来。 */
type MenuFn = Arc<dyn Fn(&str) + Send + Sync>;
type EventFn = Arc<dyn Fn(u32) + Send + Sync>;

struct Slot {
    def: TrayDef,
    hicon: isize,
    on_menu: MenuFn,
    /// 参数是鼠标消息（WM_LBUTTONUP / WM_LBUTTONDBLCLK）
    on_event: EventFn,
}

static SLOT: Mutex<Option<Slot>> = Mutex::new(None);
static MSG_HWND: Mutex<isize> = Mutex::new(0);
static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

/// Explorer 重启后广播的 `TaskbarCreated` 消息号。
///
/// Explorer 重启会清空整个通知区；不重新 NIM_ADD 的话，程序还在跑，
/// 托盘图标却永远消失 —— 用户只能去任务管理器退出。
fn taskbar_created_msg() -> u32 {
    *TASKBAR_CREATED.get_or_init(|| unsafe {
        let name = wide("TaskbarCreated");
        RegisterWindowMessageW(PCWSTR(name.as_ptr()))
    })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// PNG 字节 → HICON。用 32 位带 alpha 的 DIB 直接塞像素，再由 mask 兜底。
fn hicon_from_png(bytes: &[u8]) -> Option<isize> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (img.width() as i32, img.height() as i32);
    if w <= 0 || h <= 0 {
        return None;
    }

    use windows::Win32::Graphics::Gdi::{
        CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };

    unsafe {
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // 负数 = 自上而下
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm_color = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            return None;
        }
        // RGBA → BGRA
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        let src = img.as_raw();
        for i in 0..(w * h) as usize {
            dst[i * 4] = src[i * 4 + 2];
            dst[i * 4 + 1] = src[i * 4 + 1];
            dst[i * 4 + 2] = src[i * 4];
            dst[i * 4 + 3] = src[i * 4 + 3];
        }

        // 掩码位图（alpha 通道已足够，这里给全 0 即可）
        let hbm_mask = CreateBitmap(w, h, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        hicon.map(|h| h.0 as isize)
    }
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    /* Explorer 重启后通知区是空的，必须重新挂图标。这一步不做，
     * 用户会看到"程序还在，托盘图标没了"，也就失去了退出入口。 */
    if msg != 0 && msg == taskbar_created_msg() {
        reinstall();
        return LRESULT(0);
    }
    if msg == WM_TRAY {
        match lparam.0 as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                // 复制出回调、**放掉锁**再调用（回调里可能反过来改托盘）
                let cb = match SLOT.lock() {
                    Ok(g) => g.as_ref().map(|s| s.on_event.clone()),
                    Err(e) => e.into_inner().as_ref().map(|s| s.on_event.clone()),
                };
                if let Some(cb) = cb {
                    cb(lparam.0 as u32);
                }
            }
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        }
        return LRESULT(0);
    }
    if msg == WM_COMMAND {
        let cmd_id = wparam.0 & 0xFFFF;
        let picked = {
            let g = match SLOT.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            g.as_ref().and_then(|s| s.def.items.get(cmd_id.wrapping_sub(1)).map(|it| {
                (it.0.clone(), it.1.clone())
            }))
        };
        if let Some((id, text)) = picked {
            if text != "-" && !id.is_empty() {
                // 同上：锁只用来复制 Arc，绝不在持锁期间跑回调
                let cb = match SLOT.lock() {
                    Ok(g) => g.as_ref().map(|s| s.on_menu.clone()),
                    Err(e) => e.into_inner().as_ref().map(|s| s.on_menu.clone()),
                };
                if let Some(cb) = cb {
                    cb(&id);
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn show_menu(hwnd: HWND) {
    let items = {
        let g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_ref() {
            Some(s) => s.def.items.clone(),
            None => return,
        }
    };
    if items.is_empty() {
        return;
    }

    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let mut idx: u32 = 1;
        for (_, text, checked) in &items {
            if text == "-" {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                // 分隔线不占命令位，但为了索引对齐仍占一格
                idx += 1;
                continue;
            }
            let mut flags = MF_STRING;
            if *checked {
                flags |= MF_CHECKED;
            }
            let w = wide(text);
            let _ = AppendMenuW(menu, flags, idx as usize, PCWSTR(w.as_ptr()));
            idx += 1;
        }

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        // TrackPopupMenu 的两个经典前置：置前台 + 补一条空消息，
        // 否则点菜单外面时菜单不会消失。
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        // 没开 TPM_RETURNCMD，选中项会以 WM_COMMAND 回到 wndproc；
        // 这里只需要处理「按 ESC / 点外面取消」的情况。
        let _ = cmd;
    }
}

fn ensure_msg_window() -> Option<HWND> {
    let cached = *MSG_HWND.lock().ok()?;
    if cached != 0 {
        return Some(HWND(cached as *mut core::ffi::c_void));
    }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class_name = wide("QS_TrayHostWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc); // 已注册时返回 0，无害

        let hwnd = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;
        *MSG_HWND.lock().ok()? = hwnd.0 as isize;
        Some(hwnd)
    }
}



fn fill_nid(nid: &mut NOTIFYICONDATAW, hwnd: HWND, hicon: isize, tip: &str) {
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = HICON(hicon as *mut core::ffi::c_void);
    let t = wide(tip);
    let n = t.len().min(127);
    nid.szTip[..n].copy_from_slice(&t[..n]);
}

/// 用已保存的槽位重新 NIM_ADD（Explorer 重启 / 首次安装失败时用）。
///
/// 不重建 HICON、不换回调：只补通知区那一条记录。
pub fn reinstall() {
    let Some(hwnd) = ensure_msg_window() else { return };
    let (hicon, tip) = {
        let g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_ref() {
            Some(s) => (s.hicon, s.def.tip.clone()),
            None => return,
        }
    };
    if hicon == 0 {
        return;
    }
    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, &tip);
    let mut ok = false;
    for attempt in 0..3 {
        ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        if ok {
            break;
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    crate::win::log(if ok {
        "tray: 已重新挂到通知区（TaskbarCreated / 重试）"
    } else {
        "tray: 重新挂载失败（Explorer 可能还没就绪）"
    });
}

/// 安装（或替换）托盘图标。
pub fn install(def: TrayDef, icon_png: &[u8], on_menu: MenuFn, on_event: EventFn) -> bool {
    let Some(hwnd) = ensure_msg_window() else {
        return false;
    };
    let hicon = hicon_from_png(icon_png).unwrap_or(0);

    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, &def.tip);
    // 初值用不上（紧接着就被赋值），写成延迟初始化，省掉一条 unused_assignments
    let add_ok;
    unsafe {
        add_ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        // 先 ADD 再 MODIFY 一次，避免同名残留图标不刷新
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
    crate::t::trace(&format!(
        "tray: hwnd={:?} hicon={} add_ok={} items={} tip={}",
        hwnd.0,
        hicon,
        add_ok,
        def.items.len(),
        def.tip.chars().take(12).collect::<String>()
    ));

    /* v2.23.12：万一之前已经装过一次（`install` 被重复调用），
     * 把旧图标的句柄销毁掉 —— 否则每装一次漏一个 HICON（GDI 句柄）。
     * `set_icon` 一直有这个处理，这里以前漏了。 */
    let old_icon = {
        let mut g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        let old = g.as_ref().map(|s| s.hicon).unwrap_or(0);
        *g = Some(Slot {
            def,
            hicon,
            on_menu,
            on_event,
        });
        old
    };
    if old_icon != 0 && old_icon != hicon {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(HICON(
                old_icon as *mut core::ffi::c_void,
            ));
        }
    }
    /* 装不上（`Shell_NotifyIconW` 返回 false，常见于资源管理器正在重启）
     * 现在会传回 false，让调用方记一条日志 —— 以前恒 `true`，
     * 于是"托盘没装上"在日志里完全看不出来。 */
    add_ok
}

/// 右下角通知（托盘气球）。
///
/// 走 `NIF_INFO`：Windows 会把它画在**任务栏右下角（通知区）**，Win10/11 上是
/// 一条系统通知 —— 默认约 5 秒自动消失，鼠标划上去/点 ✕ 也能提前关掉。
///
/// 为什么不用自建窗口：
///   · 这是"提示一下刚才用了什么功能"，不该抢焦点、也不该占鼠标；
///   · 托盘图标本来就在，复用它是系统原生观感，且**不需要**额外的 WebView 进程；
///   · 唯一代价是时长由系统决定（`uTimeout` 只有 XP 时代才认），所以调用方
///     自己做节流（见 main.rs 的 `notify_feature`）。
/// ⚠ **v2.6.8 起不再用于"正在使用什么功能"的提示** —— 那条改成了应用自己画的
/// 右下角小窗（见 `toast.rs` / `ui/toast.html`），因为系统气泡的时长和样式
/// 都由 Windows 说了算，用户要求"内置提示 + 时长可配"。
/// 保留这个函数是为了托盘菜单里的系统级提示还有路可走，别再往业务上用。
/// 退出前把通知区图标摘掉（`NIM_DELETE`）。
///
/// 不摘的后果：进程没了、图标还挂在通知区，**要等鼠标划过才消失** ——
/// 用户会看到一个点了没反应的僵尸图标（有人的托盘里能同时留着好几个）。
/// 这条路以前是空的（`t.rs` 早期注释里就写着 "trayhost::remove 被删了"）。
pub fn remove() {
    let Some(hwnd) = ensure_msg_window() else { return };
    let hicon = {
        let g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_ref() {
            Some(s) => s.hicon,
            None => return,
        }
    };
    if hicon == 0 {
        return;
    }
    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, "");
    /* Explorer 忙 / 正在重启时 NIM_DELETE 会失败。失败还照常销毁 HICON，
     * 通知区就可能留下一个"空壳/僵尸"图标 —— 用户以为程序没退干净。
     * 重试三次，成功后才清槽并销毁句柄；全失败就保留现场，下一次退出再试。 */
    let mut deleted = false;
    for attempt in 0..3 {
        if unsafe { Shell_NotifyIconW(NIM_DELETE, &nid).as_bool() } {
            deleted = true;
            break;
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    if !deleted {
        crate::win::log("tray: NIM_DELETE 连续失败（Explorer 可能正在重启）—— 图标句柄保留待下次清理");
        return;
    }
    if let Ok(mut g) = SLOT.lock() {
        if let Some(s) = g.as_mut() {
            if s.hicon == hicon {
                s.hicon = 0;
            }
        }
    }
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(HICON(
            hicon as *mut core::ffi::c_void,
        ));
    }
}
/// 发出托盘系统通知，返回 Windows 是否接受了这次通知。
///
/// v3.0.9：返回值供启动通知记录/兜底 —— `Shell_NotifyIconW` 失败通常意味着
/// 托盘还没挂上（登录初期 Explorer 未就绪），调用方可以据此改走应用内提示。
pub fn balloon(title: &str, text: &str) -> bool {
    let Some(hwnd) = ensure_msg_window() else {
        return false;
    };
    let (hicon, tip) = {
        let g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_ref() {
            Some(s) => (s.hicon, s.def.tip.clone()),
            None => return false,
        }
    };
    if hicon == 0 {
        return false;
    }
    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, &tip);
    nid.uFlags |= NIF_INFO;
    let t = wide(title);
    let n = t.len().min(63);
    nid.szInfoTitle[..n].copy_from_slice(&t[..n]);
    let b = wide(text);
    let m = b.len().min(255);
    nid.szInfo[..m].copy_from_slice(&b[..m]);
    nid.dwInfoFlags = NIIF_INFO;
    // 老系统认这个（毫秒），Win10+ 由系统的通知时长接管
    nid.Anonymous.uTimeout = 5000;
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
}

pub fn set_icon(png: &[u8]) {
    let Some(hwnd) = ensure_msg_window() else { return };    let hicon = match hicon_from_png(png) {
        Some(h) => h,
        None => return,
    };
    let tip = {
        let g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_ref() {
            Some(s) => s.def.tip.clone(),
            None => return,
        }
    };
    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, &tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
    let old = {
        let mut g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_mut() {
            Some(s) => {
                let o = s.hicon;
                s.hicon = hicon;
                o
            }
            None => 0,
        }
    };
    if old != 0 {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(HICON(
                old as *mut core::ffi::c_void,
            ));
        }
    }
}

pub fn set_tooltip(tip: &str) {
    /* v2.23.21：这段原来是**三次独立加锁 + 一段死代码**
     * （`clone_def()` 拷一份又丢掉、`let _ = hicon;`），读起来像在改图标，
     * 实际只是更新提示文字。现在收成一次加锁：取 hwnd + hicon，
     * 同时把 SLOT 里的 tip 换掉（菜单重建等地方会读它）。 */
    let Some(hwnd) = ensure_msg_window() else { return };
    let hicon = {
        let mut g = match SLOT.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        match g.as_mut() {
            Some(s) => {
                s.def.tip = tip.to_string();
                s.hicon
            }
            None => return,
        }
    };
    let mut nid = NOTIFYICONDATAW::default();
    fill_nid(&mut nid, hwnd, hicon, tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}
pub fn set_menu(items: Vec<(String, String, bool)>) {
    let mut g = match SLOT.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if let Some(s) = g.as_mut() {
        s.def.items = items;
    }
}



