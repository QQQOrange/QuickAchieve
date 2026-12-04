//! 收藏夹命令：面板弹出、复制、回填到原窗口、挑图。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`app`, `bar_hwnd`, `show_bar`, `st`

use super::*;

/* ==================================================================== */
/* 收藏夹                                                                */
/* ==================================================================== */

/// 解析用户录的组合键（如 `"Ctrl+Alt+F"`、`"Ctrl+Shift+1"`、`"Win+Shift+S"`）。
/// 返回 `(ctrl, alt, shift, win, 主键 vk)`。空串 / 解析不了 → None（= 没启用）。
///
/// ⚠ 不能只是"忽略认不出的修饰键"：设置页允许录 `win+shift+s` 这类组合
/// （`settings.js` 的录制器会把 metaKey 记成 `win`），以前这里丢了 Win 键、
/// 又把 `win+shift+s` 当成 `shift+s` 去匹配 —— 保存成功、界面回显正常，
/// 但那个热键永远不会触发，用户只会觉得"收藏夹快捷键时灵时不灵"。
/// 现在把 Win 算进修饰键，并和 `win::parse_hotkey` 的口径保持一致。
pub(crate) fn parse_hotkey(s: &str) -> Option<(bool, bool, bool, bool, u32)> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (mut c, mut a, mut sh, mut w, mut main) = (false, false, false, false, None);
    for part in s.split('+') {
        let p = part.trim();
        if p.is_empty() {
            continue; // "ctrl++t" 这种手滑多打的加号，容错
        }
        match p.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => c = true,
            "ALT" | "MENU" => a = true,
            "SHIFT" => sh = true,
            "WIN" | "WINDOWS" | "SUPER" | "META" | "CMD" => w = true,
            _ => {
                let up = p.to_ascii_uppercase();
                main = Some(match up.as_str() {
                    // F1~F12
                    f if f.len() >= 2 && f.starts_with('F') && f[1..].chars().all(|x| x.is_ascii_digit()) => {
                        let n: u32 = f[1..].parse().ok()?;
                        if !(1..=12).contains(&n) { return None; }
                        0x70 + n - 1
                    }
                    // 单个字母 / 数字
                    ch if ch.chars().count() == 1 => {
                        // 上面那个 count()==1 已经保证了有字符，但这里还是不写 unwrap：
                        // 一旦哪天判断条件被改动（比如放宽成"≤2 个字符"），unwrap 就会
                        // 变成一条能把程序带走的 panic。取不到就当这个键不合法。
                        let x = ch.chars().next()?;
                        if x.is_ascii_alphabetic() {
                            0x41 + (x.to_ascii_uppercase() as u32 - 'A' as u32)
                        } else if x.is_ascii_digit() {
                            0x30 + (x as u32 - '0' as u32)
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                });
            }
        }
    }
    // 必须带至少一个修饰键，不然连打字都会触发
    let need_mod = c || a || sh || w;
    match (need_mod, main) {
        (true, Some(v)) => Some((c, a, sh, w, v)),
        _ => None,
    }
}

/// 全局快捷键唤起收藏夹：弹一条贴鼠标的横条，并让前端把收藏面板打开。
/// 面板里没有指定目录 → 前端把所有一级目录都列出来。
pub(crate) fn show_fav_panel_bar() {
    show_bar(String::new(), true, false, None);
    let _ = app().emit_to("bar", "qs://fav-open", serde_json::json!({}));
}

// 收藏面板「拖左边缘 / 左下角」调宽的原理已换代：不再平移召唤锚点
// （那招只在「贴鼠标」模式有效，划词唤起的「贴文字」模式下 ix2 取的是
// 光标 x，锚点怎么移都白搭，用户看到的就是左边拉不动、横条反而往右滑）。
// 现在 layout_bar 收一个「钉住点」（pin_x/pin_y = 横条自身偏移），
// 窗口摆放钉横条、命中判定仍用整棵包围盒 —— 面板向左探出多少，
// 窗口左缘就跟着长多少，横条原地不动。详见 layout_bar 的文档。

/// 从收藏树里找出一条内容并**放进剪贴板**。
/// 文字直接放；图片把 dataURL 解码回字节再转成 CF_DIB。
/// 返回给人看的提示文案（前端拿去弹 toast）。
#[crate::t::command]
fn fav_copy(id: String) -> String {
    let groups = match st().cfg.lock() {
        Ok(c) => c.favorites.clone(),
        Err(_) => return "配置读不了".into(),
    };
    let Some(item) = config::find_fav_item(&groups, &id) else {
        return "没找到这条收藏（可能已被删除）".into();
    };
    if item.kind == "image" {
        let b64 = item.image.split("base64,").nth(1).unwrap_or("");
        if b64.is_empty() {
            return "这张图片的内容是空的".into();
        }
        let bytes = config::base64_decode(b64);
        if bytes.is_empty() {
            return "这张图片解码失败".into();
        }
        let ok = clip::set_image(&bytes);
        win::log(&format!(
            "fav_copy: id={id} kind=image {} 字节 结果={}",
            bytes.len(),
            if ok { "已复制" } else { "复制失败（剪贴板被占）" }
        ));
        return if ok {
            format!("已复制图片{}", if item.remark.is_empty() { "" } else { "：" }.to_string() + &item.remark)
        } else {
            "图片复制失败".into()
        };
    }
    if item.text.is_empty() {
        return "这条收藏是空的".into();
    }
    // 带格式的内容（颜色/加粗…）：CF_HTML + CF_UNICODETEXT 一起给，
    // 粘到 Word / 邮件里颜色不丢，记事本这类只吃纯文本的自动退化。
    // 没有 html 字段的老数据走原来的纯文本路径，行为不变。
    let copied = if item.html.is_empty() {
        clip::set_text(&item.text)
    } else {
        clip::set_rich_text(&item.text, &item.html)
    };
    /* v2.23.40：**结果要留痕**。原来这条链路只在"注入失败"时有日志，
     * 正常走"复制到剪贴板"这条路一个字都不写 —— 用户报"点收藏没反应"时
     * 日志里什么都查不到（本轮就是被这个绊住的：整份日志 0 条 fav_ 记录，
     * 分不清是"没用过"还是"用了没生效"）。 */
    win::log(&format!(
        "fav_copy: id={id} kind=text html={} 结果={}",
        if item.html.is_empty() { "否" } else { "是" },
        if copied { "已复制" } else { "复制失败（剪贴板被占）" }
    ));
    if copied {
        format!("已复制{}", if item.remark.is_empty() { "" } else { "：" }.to_string() + &item.remark)
    } else {
        "复制失败".into()
    }
}

/// 把焦点还给「收藏夹条目要注入的那个窗口」，并把横条的内部状态摆正。
///
/// 为什么不直接用 `focus_bar(false)`：那个函数末尾会先
/// `SetForegroundWindow(prev_fg)`，而我们紧接着还要 `SetForegroundWindow(target)`
/// —— 第二次调用时我们**已经不是前台进程**了，Windows 的前台锁定会让它静默失败
/// （表现就是"文字打到别处去了"或"没进去"）。这里自己来：只把横条设回
/// 「不激活」（免得它又把焦点抢回来），再一次把目标提到前台。
pub(crate) fn restore_focus_to(hwnd: HWND) {
    let bar = bar_hwnd();
    if !bar.0.is_null() {
        win::set_noactivate(bar, true);
    }
    if let Ok(mut g) = st().geo.lock() {
        // 焦点已经交出去了：dismiss_bar 里那条"还给上一次前台"就不该再动
        g.focused = false;
        g.prev_fg = 0;
    }
    // ⚠ 必须用 force_foreground 而不是 set_foreground：面板可能是被全局快捷键
    //   **程序化**打开的，那时我们并不持有前台权限，普通 SetForegroundWindow 会被
    //   前台锁定静默拒绝（探针实测到了）。
    win::force_foreground(hwnd);
}

/// 收藏夹条目**点下去**的统一入口（横条收藏面板用）。
///
/// 分流规则（用户口径，原话）：
///   「正确的逻辑应是输入到鼠标触发位置所在的其他软件的文本框中，只有当鼠标下的
///     软件没有可用文本框时，才复制到剪贴板」。
///
/// 所以这里是**注入优先**：
///   ① 触发时鼠标底下那个软件有可用文本框（`trigger_has_text`）→ 把焦点还给它、
///      逐字符注入（**完全不碰剪贴板**，用户原来复制的东西不会被动）；
///   ② 其余情况（没有文本框 / 图片条目 / 文字为空 / 那个软件已经关了）→ 退回复制。
///
/// 为什么不在前端判断：前端看不到窗口。前台窗口在面板打开那一刻就变成我们自己了，
/// 「鼠标下面是谁、它有没有文本框」只有 Rust 侧在 `show_bar` 时的快照里存着。
#[crate::t::command]
fn fav_send(id: String) -> String {
    // v2.23.40：入口留痕（"点了但没生效"和"根本没点"是两类完全不同的排查方向）
    win::log(&format!("fav_send: id={id}"));
    let groups = match st().cfg.lock() {
        Ok(c) => c.favorites.clone(),
        Err(_) => return "配置读不了".into(),
    };
    let Some(item) = config::find_fav_item(&groups, &id) else {
        return "没找到这条收藏（可能已被删除）".into();
    };

    if item.kind != "image" {
        // 纯文本影子：带格式条目也有一份 it.text（前端每次编辑时派生），
        // 注入只能送纯文本，所以直接用它。
        let plain = if item.text.is_empty() {
            String::new()
        } else {
            item.text.clone()
        };
        if !plain.is_empty() {
            let ctx = st()
                .geo
                .lock()
                .map(|g| (g.trigger_hwnd, g.trigger_has_text))
                .unwrap_or((0, false));
            let (th, has_text) = ctx;
            if has_text && th != 0 {
                let target = HWND(th as *mut c_void);
                if win::is_visible(target) && !win::is_minimized(target) {
                    // 焦点必须先还给目标软件：不还的话这些按键会打到**我们自己**
                    // 的窗口上 —— 那正是用户报的那个 bug（文字进了收藏夹窗口自己的
                    // 搜索框）。切换只做**一次**，理由见 restore_focus_to。
                    restore_focus_to(target);
                    // 目标进程切换前台 + 恢复它自己的焦点控件要一点时间，
                    // 太早注入按键会丢到切换过程中（Windows 会丢弃前台切换瞬间的输入）
                    std::thread::sleep(Duration::from_millis(60));

                    /* ⚠ 注入前**必须复核前台到底是谁**。SetForegroundWindow 有可能被
                     *   前台锁定挡下（系统策略、或用户手快又点了别的窗口），这时候硬发
                     *   按键就会打到错的窗口上 —— 前台要是还停在我们自己身上，那等于把
                     *   文字又打回了收藏夹窗口，正是用户报的那个 bug。宁可退回复制。 */
                    let fg_now = win::foreground_addr();
                    if fg_now != th {
                        if fg_now == bar_hwnd().0 as isize {
                            win::log("fav_send: 前台仍是我们自己（前台锁定挡下了切换）→ 退回复制");
                        } else {
                            win::log(&format!(
                                "fav_send: 前台变成了 0x{fg_now:x}（不是目标 0x{th:x}）→ 退回复制"
                            ));
                        }
                    } else {
                        win::send_text(&plain);
                        let title = win::window_title(target);
                        win::log(&format!(
                            "fav_send: 已注入 {} 字到 hwnd=0x{:x}「{}」",
                            plain.chars().count(),
                            th as usize,
                            title
                        ));
                        return format!(
                            "已输入到{}",
                            if title.is_empty() { "当前软件".to_string() } else { format!("「{title}」") }
                        );
                    }
                } else {
                    win::log(&format!(
                        "fav_send: 目标窗口 hwnd=0x{:x} 已关闭/最小化 —— 退回复制",
                        th as usize
                    ));
                }
            } else {
                win::log(&format!(
                    "fav_send: 触发现场没有可用文本框（hwnd=0x{:x}）—— 复制到剪贴板",
                    th as usize
                ));
            }
        }
    }
    fav_copy(id)
}

/// 弹系统文件对话框挑一张图，压一压、转成 dataURL 返回给前端。
/// 收藏夹跟着 config.json 一起备份，所以图片必须内嵌（体积靠压缩控制）。
#[crate::t::command]
fn fav_pick_image() -> Value {
    // ⚠ 文件对话框**必须**跑在主线程上（理由同 pick_icon / export_config：
    //   rfd 的对话框要自己抽消息，从命令线程调起会把横条窗口一起拖死 ——
    //   DWM 给它套一层 Ghost 替身，表现为"设置里加图片时横条卡住/变透明"）。
    //   以前这里漏掉了这一层直接 pick_file()。
    //   要拿返回值，就用一条一次性通道把主线程挑到的路径传回来。
    let (tx, rx) = std::sync::mpsc::channel();
    let queued = app()
        .run_on_main_thread(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("图片", &["png", "jpg", "jpeg", "bmp", "webp", "gif"])
                .pick_file();
            let _ = tx.send(picked);
        })
        .is_ok();
    if !queued {
        return json!({ "ok": false, "error": "弹不出文件选择框（主线程忙），稍后再试" });
    }
    /* ⚠ v2.23.10：这里原来是**无超时**的 `rx.recv()`。
     * `run_on_main_thread` 在没有内联执行的那个版本里，这个 Job 永远轮不到 ——
     * 于是点「添加图片」= 整个程序永久冻死，只能任务管理器杀。
     * 现在那条已经改成"在主线程就内联执行"，正常不会再卡；但这里仍然加超时兜底：
     * 万一将来又出类似回归，用户看到的是"2 分钟后提示超时"，而不是死机。 */
    let Ok(Some(path)) = rx.recv_timeout(Duration::from_secs(120)) else {
        return json!({ "ok": false, "error": "cancelled" });
    };
    // 文件本身可能很大（几十 MB 的原图），先按体积挡一道再读进内存
    if let Ok(m) = std::fs::metadata(&path) {
        if m.len() > 64 * 1024 * 1024 {
            return json!({ "ok": false, "error": "这张图太大了（超过 64MB），换一张吧" });
        }
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => return json!({ "ok": false, "error": format!("读不了文件：{e}") }),
    };
    // 收藏那档压得更狠（长边 1024），配置文件里存 dataURL，体积敏感
    let data = ocr::compress_for_favorites(&bytes);
    if data.is_empty() {
        return json!({ "ok": false, "error": "这张图读不出来（可能不是图片）" });
    }
    let is_png = data.len() > 8 && data[..8] == *b"\x89PNG\r\n\x1a\n";
    let mime = if is_png { "image/png" } else { "image/jpeg" };
    json!({
        "ok": true,
        "dataUrl": format!("data:{mime};base64,{}", config::base64(&data)),
        "bytes": data.len(),
    })
}

