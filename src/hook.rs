//! 全局低级钩子：鼠标左键（判拖选）与键盘（Ctrl+C 兜底）。
//!
//! 低级钩子的回调跑在装钩子的那个线程里，而且有 LowLevelHooksTimeout 限制
//! （默认 300ms），所以回调里绝不做重活 —— 只把事件丢进 channel，
//! 真正的判断和取词交给消费线程。
//!
//! # v3.0.5：channel 改成有界 + Move 不再走 channel
//!
//! 以前这里是**无界** `mpsc::channel`，而 `WM_MOUSEMOVE` 在左键按着时是
//! 每秒上千条（1000Hz 高刷鼠标）。消费线程一旦被取词流程（读剪贴板、
//! 模拟 Ctrl+C、等 OCR）拖住，队列就**无上限地涨**：
//!
//! * 内存：每条 `Ev` 24 字节，一秒卡顿就是几十 KB，长时间卡顿能堆到几百 MB；
//! * 更要命的是钩子回调里的 `tx.send()` 在无界 channel 上是**永不阻塞**的，
//!   但堆到后面 `send` 本身要抢 `TX` 那把 `Mutex`、还要分配节点 ——
//!   回调跑在**系统输入的关键路径**上，撞上 300ms 的 `LowLevelHooksTimeout`
//!   就会被系统**静默摘钩**（用户侧表现："用了一会儿划词就不灵了，重启才好"）。
//!
//! 现在两条改动：
//!
//! 1. `Down` / `Up` / `RDown` / `KeyDown` / `KeyUp` 走**有界** `SyncSender`
//!    （`CHANNEL_CAP` = 256），满了就 `try_send` 丢弃并计数（`dropped_events`），
//!    绝不在钩子里阻塞、也绝不在钩子里写日志（文件 I/O 同样会撞超时）。
//! 2. `Move` **彻底不进 channel**了 —— 消费线程对它的全部需求就是
//!    "这次手势里有没有拖出去超过 4px"，于是在钩子里用两个 `AtomicU32`
//!    `fetch_max` 记最大位移，消费线程在 `Ev::Up` 时 `take_move_max()` 一次取走。
//!    零 channel 压力、零分配，而且**比原来更可靠**：以前 Move 事件被系统
//!    合并/丢失时 `dragging` 会恒为 false（r93 修的就是这个），现在最大值
//!    不会丢。

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, SyncSender, TrySendError};
use std::sync::Mutex;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, MSG, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::clip;
use crate::win;

/* ------------------------------------------------------------------ */
/* 热键独占（v2.23.6）                                                  */
/* ------------------------------------------------------------------ */

/// 一个"要独占"的组合键。
///
/// # 为什么要独占
///
/// 用户原话：「在这个软件里面设置快捷键，但这个快捷键跟系统的其他快捷键冲突的
/// 情况下，那要保证这个快捷键只会激发我们这个软件里的功能。」
///
/// 也就是说：热键撞车时，**本软件赢**，另一个软件收不到这次按键。
///
/// # 为什么必须在这里做
///
/// 我们的判断一直发生在**消费线程**（`main.rs` 的 `Ev::KeyDown` 分支）——
/// 那是异步的，等它跑起来时按键早已传给目标程序了，想拦也来不及。
/// 能拦住的地方只有低级钩子回调本身：**同步**执行、且在按键进入目标线程队列
/// **之前**，返回 `LRESULT(1)` 就等于"这次按键到此为止"。
///
/// 拦住之后仍然照常 `send(Ev::KeyDown(...))` —— 所以本软件照常响应，
/// 别的程序什么都收不到。这正是"只激发我们的功能"。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotCombo {
    pub vk: u32,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl HotCombo {
    /// 这一次按键是不是它。修饰键按**全等**比较：
    /// 录的是 `ctrl+shift+g`，那 `ctrl+g` 与 `ctrl+shift+alt+g` 都不算 ——
    /// 后者差一个 Alt 就是另一个组合，凭着"都按了 Ctrl"就抢会误伤。
    pub fn matches(&self, vk: u32, ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
        self.vk == vk && self.ctrl == ctrl && self.alt == alt && self.shift == shift && self.win == win
    }
}

/// 要独占的组合键（由 `main` 在配置变化时整份推过来）。
static STEAL: Mutex<Vec<HotCombo>> = Mutex::new(Vec::new());

/// 已经吞下的 vk：抬起时也要一起吞，否则目标程序只收到一个"无故的 keyup"。
static SWALLOWED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// 更新"要独占的组合键"。传空 = 不独占任何键（用户关掉了那个开关）。
pub fn set_steal_hotkeys(list: Vec<HotCombo>) {
    if let Ok(mut g) = STEAL.lock() {
        *g = list;
    }
    if let Ok(mut g) = SWALLOWED.lock() {
        g.clear();
    }
}

/// 热键独占开关（`hotkeyExclusive`）。关掉时列表为空，这里再兜一道。
static STEAL_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_steal_enabled(on: bool) {
    STEAL_ON.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// 按下沿：要不要吞掉这次按键。
///
/// 三条硬规矩：
///   1. **我们自己注入的按键绝不吞**（`dwExtraInfo == SELF_INJECT_TAG`）——
///      取词时模拟的 Ctrl+C、唤起外部软件的热键都靠它，吞了就自废武功；
///   2. **Ctrl+C 绝不吞**：它是"借一下剪贴板"的复制键，吞掉等于把用户的
///      复制功能弄坏（而且我们本来就要放它过去才能让目标程序复制）；
///   3. 只有**完全等于**配置里那几个组合才吞。
fn should_swallow_down(info: &windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT) -> bool {
    use std::sync::atomic::Ordering;
    if !STEAL_ON.load(Ordering::Relaxed) {
        return false;
    }
    if info.dwExtraInfo == win::SELF_INJECT_TAG {
        return false;
    }
    /* v2.23.59：**凡是"复制"这一类组合键，一律不抢**（用户口径：
     * 「不能拦截复制命令」）。
     *
     * 覆盖三种常见复制：
     *   · Ctrl+C        —— 通用复制；
     *   · Ctrl+Shift+C  —— 终端里的复制（Windows Terminal / cmd / PowerShell）；
     *   · Ctrl+Insert   —— 老式复制，很多编辑器仍支持。
     * 以前只挡了第一种，而且条件里还要求"没按 Shift" —— 于是用户如果
     * 把 ctrl+shift+c 配成了自己的热键，终端里按复制就会被吞掉。 */
    let ctrl_now = win::ctrl_down();
    let alt_now = win::alt_down();
    let win_now = win::win_down();
    let is_copy_key = (info.vkCode == 0x43 && !alt_now && !win_now)
        || (info.vkCode == 0x2D && !alt_now && !win_now); // 0x2D = Insert
    if ctrl_now && is_copy_key {
        return false;
    }
    let (c, a, s, w) = (ctrl_now, alt_now, win::shift_down(), win_now);
    let hit = match STEAL.lock() {
        Ok(g) => g.iter().any(|h| h.matches(info.vkCode, c, a, s, w)),
        Err(_) => false,
    };
    if hit {
        if let Ok(mut g) = SWALLOWED.lock() {
            if !g.contains(&info.vkCode) {
                g.push(info.vkCode);
            }
        }
    }
    hit
}

/// 抬起沿：按下时吞过，这里也要吞。
fn should_swallow_up(vk: u32) -> bool {
    use std::sync::atomic::Ordering;
    if !STEAL_ON.load(Ordering::Relaxed) {
        return false;
    }
    match SWALLOWED.lock() {
        Ok(mut g) => match g.iter().position(|x| *x == vk) {
            Some(i) => {
                g.remove(i);
                true
            }
            None => false,
        },
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 串行保护：下面几条测试都要改写**进程级全局** `TX` / `TX_CRIT` 槽位。
    ///
    /// # 为什么必须有这把锁（v3.0.6）
    ///
    /// `cargo test` 默认**多线程并行**跑同一个测试二进制里的所有 `#[test]`。
    /// `channel_满了丢弃并计数` 会把全局 `TX` 临时换成一个容量 2 的测试通道、
    /// 跑完再置回 `None`；`关键事件走独立通道永不丢弃` 会换 `TX_CRIT`。
    /// 两条测试并行时就会互相看到对方的槽位（一条在测"满了丢弃"，另一条的
    /// 事件却被扔进了容量 2 的测试通道里），表现为**随机 flake** —— 而且
    /// 这种 flake 只在 CI 上偶发、本地永远复现不了，排查成本极高。
    ///
    /// 所以所有碰全局槽位的测试都先拿这把锁，串行执行。
    /// `Mutex` 中毒（某条测试 panic 了）时用 `into_inner` 继续，别让一条
    /// panic 把后面所有测试全带崩。
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn 串行锁() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// v2.23.6：热键独占的匹配必须**严格全等**。
    ///
    /// 这条守的是"抢错键"：只要改成"修饰键包含即可"，用户录了
    /// `ctrl+shift+g`，那么 `ctrl+g`、`ctrl+shift+alt+g` 都会被他抢走 ——
    /// 别的软件那些看起来无关的快捷键会**突然失灵**，而且完全查不出原因
    /// （本软件没有任何界面会提示"我占用了一大片组合"）。
    #[test]
    fn exclusive_combo_requires_exact_modifiers() {
        let g = HotCombo { vk: 0x47, ctrl: true, alt: false, shift: true, win: false };
        // 一模一样才算命中
        assert!(g.matches(0x47, true, false, true, false));
        // 少一个修饰键：不算
        assert!(!g.matches(0x47, true, false, false, false), "ctrl+g 不该被抢");
        // 多一个修饰键：不算
        assert!(!g.matches(0x47, true, true, true, false), "ctrl+alt+shift+g 不该被抢");
        assert!(!g.matches(0x47, true, false, true, true), "带 Win 的是另一个组合");
        // 主键不同：不算
        assert!(!g.matches(0x48, true, false, true, false));
    }

    /// v3.0.5：拖动轨迹改成"记最大位移"之后，判据必须与旧代码逐字等价。
    ///
    /// 旧代码（消费线程里逐条 Move 比对）：
    /// `if (x - dx).abs() > 4 || (y - dy).abs() > 4 { dragging = true; }`
    /// —— 也就是"**任意一帧**离起点超过 4px 就算拖拽"。
    ///
    /// 新代码用 `fetch_max` 记最大位移，所以要钉住三件事：
    ///   ① 拖出去再拖回原点仍然算拖拽（旧代码 Move 版能判 true，
    ///      若改成"只看最后一帧坐标"就会退化成 false —— 这正是不能那样改的原因）；
    ///   ② 位移是**绝对值**（往左 / 往上拖和往右 / 往下拖等价）；
    ///   ③ `take_move_max` 取走后必须清零，否则会污染下一次手势。
    #[test]
    fn 最大位移与逐帧判定等价() {
        note_down(100, 100);
        // 没动过：不算拖拽
        assert_eq!(take_move_max(), (0, 0));

        // 拖出去 30px 再拖回原点：旧代码里某一帧已经 > 4 → dragging = true
        note_down(100, 100);
        note_move(130, 100);
        note_move(100, 100);
        let (dx, dy) = take_move_max();
        assert!(dx > 4 && dy == 0, "拖出去再拖回来必须仍算拖拽，实际 ({dx},{dy})");

        // 往负方向拖：绝对值
        note_down(500, 500);
        note_move(500 - 9, 500 - 3);
        let (dx, dy) = take_move_max();
        assert_eq!((dx, dy), (9, 3));

        // 只在 4px 以内抖动：不算拖拽（边界：> 4 才算）
        note_down(0, 0);
        note_move(4, 4);
        note_move(-4, -4);
        let (dx, dy) = take_move_max();
        assert!(dx <= 4 && dy <= 4, "4px 以内不该算拖拽，实际 ({dx},{dy})");

        // 取走后清零：下一次手势不会读到上一次的残留
        assert_eq!(take_move_max(), (0, 0));

        // 新一次按下会清零上一轮残留（钩子里 note_down 在 send(Down) 之前调）
        note_down(0, 0);
        note_move(999, 999);
        note_down(0, 0);
        assert_eq!(take_move_max(), (0, 0), "note_down 必须清掉上一轮的最大位移");
    }

    /// v3.0.9：`take_move_max` 改由钩子在 `Up` 入队前当场取走，快照随事件走 ——
    /// 之后哪怕下一次手势的 `note_down` 清零了原子量，A 的快照仍然是 A 的。
    /// （v3.0.6 记录的跨手势窄竞态就断在这里。）
    #[test]
    fn 位移快照随事件走不受下一次手势影响() {
        note_down(10, 10);
        note_move(60, 10);
        // 手势 A 的 Up：钩子在这里取快照
        let snap_a = take_move_max();
        assert_eq!(snap_a, (50, 0));
        // 手势 B 立刻开始（消费线程还没来得及处理 A 的 Up）
        note_down(0, 0);
        note_move(1, 1);
        assert_eq!(snap_a, (50, 0), "A 的快照不能被 B 的 note_down/note_move 改写");
        assert_eq!(take_move_max(), (1, 1), "B 的最大位移只属于 B");
    }

    /// v3.0.5：channel 满了必须**丢弃并计数**，绝不能阻塞钩子回调。
    ///
    /// 这条守的是"钩子被系统静默摘掉"：低级钩子有 300ms 的
    /// `LowLevelHooksTimeout`，回调里只要阻塞（`SyncSender::send` 在满队列上
    /// 就是阻塞的）就会被系统摘钩且不通知我们 —— 用户侧表现是
    /// "用了一会儿划词就不灵了，重启才好"。
    #[test]
    fn channel_满了丢弃并计数() {
        use std::sync::mpsc::sync_channel;
        let _串行 = 串行锁();
        let (tx, _rx) = sync_channel::<Ev>(2);
        {
            let mut g = TX.lock().expect("TX 锁不该中毒");
            *g = Some(tx);
        }
        /* ⚠ `TX_CRIT` 必须显式清空：别的测试可能留下一个测试用的 `Sender`，
         * 而 `send()` 会按事件类型分流 —— `KeyUp` 走 `TX`，但只要 `TX_CRIT`
         * 里留着东西，后面新增的关键事件测试就会被污染。这里清成 `None`
         * 让"关键通道没装"这件事在本测试里是确定的。 */
        {
            let mut g = TX_CRIT.lock().expect("TX_CRIT 锁不该中毒");
            *g = None;
        }
        let before = dropped_events();
        // 容量 2：前两条进得去，第三条必须被丢掉（`_rx` 一直不收）
        send(Ev::KeyUp(1));
        send(Ev::KeyUp(2));
        send(Ev::KeyUp(3));
        assert_eq!(dropped_events() - before, 1, "第三条应被丢弃并记一次");
        // ⚠ `_rx` 必须一直活着：提前 drop 会让 `try_send` 返回 `Disconnected`
        //   而不是 `Full`，那就测不到"满了丢弃"这条路了。
        {
            let mut g = TX.lock().expect("TX 锁不该中毒");
            *g = None;
        }
    }

    /// v3.0.6：`Down` / `Up` 走独立无界通道，**一条都不能丢**。
    ///
    /// 这条守的是 QA 指出的那个静默失效：v3.0.5 只有一条有界通道，消费线程
    /// 被取词流程拖住时键盘事件会把 256 条队列灌满，于是鼠标手势的 `Down` /
    /// `Up` 被挤掉 —— 整次划词不触发，**而且日志里一个字都没有**。
    ///
    /// 构造方式：把主通道换成一个容量 1 且**永不收**的测试通道（模拟"消费线程
    /// 卡死"），再灌进 10 条 `Down` / `Up` —— 断言它们全部进了关键通道、
    /// 且 `dropped_events()` 一个都没涨。
    #[test]
    fn 关键事件走独立通道永不丢弃() {
        use std::sync::mpsc::{channel, sync_channel};
        let _串行 = 串行锁();
        // 主通道：容量 1 且不收 → 普通事件立刻开始被丢。
        let (tx, _rx_main) = sync_channel::<Ev>(1);
        {
            let mut g = TX.lock().expect("TX 锁不该中毒");
            *g = Some(tx);
        }
        // 关键通道：无界，接收端留在这里用来点数。
        let (tx_crit, rx_crit) = channel::<Ev>();
        {
            let mut g = TX_CRIT.lock().expect("TX_CRIT 锁不该中毒");
            *g = Some(tx_crit);
        }

        let before = dropped_events();
        for i in 0..10 {
            send(Ev::Down(i, i, i as u32, false));
            send(Ev::Up(i, i, i as u32, false, 0, 0));
        }
        // ① 关键通道里必须正好躺着 20 条，一条不少。
        let mut got = 0usize;
        while rx_crit.try_recv().is_ok() {
            got += 1;
        }
        assert_eq!(got, 20, "10 组 Down/Up 必须全部进关键通道，实际收到 {got} 条");
        // ② 关键事件一条都不该被计入"丢弃"。
        assert_eq!(
            dropped_events(),
            before,
            "关键事件走了有界通道并被丢弃 —— 这正是 QA 指出的静默失效"
        );
        // ③ 对照组：普通事件在同样的条件下**确实**会被丢（证明上面的
        //    "没涨"不是因为测试根本没走到丢弃那条路）。
        send(Ev::KeyUp(1));
        send(Ev::KeyUp(2));
        send(Ev::KeyUp(3));
        assert!(
            dropped_events() > before,
            "普通事件应该因为主通道满而被丢弃并计数 —— \
             如果这里也没涨，说明本测试的前提（通道确实是满的）不成立"
        );

        // 收尾：两个全局槽位都要还原，否则会污染同进程里的其它测试。
        {
            let mut g = TX.lock().expect("TX 锁不该中毒");
            *g = None;
        }
        {
            let mut g = TX_CRIT.lock().expect("TX_CRIT 锁不该中毒");
            *g = None;
        }
    }

    /// v3.0.6：`send` 必须按事件类型分流。
    ///
    /// 这条是给"以后有人把 `send` 改回单一通道"上的保险 —— 那种回退不会让
    /// 任何现有功能报错，只会让划词在消费线程繁忙时静默失效，
    /// 而上面那条行为测试只有配合这条结构断言才拦得住"分流被删掉但恰好
    /// 测试里的通道没满"的情况。
    #[test]
    fn send按事件类型分流到两条通道() {
        let src = include_str!("hook.rs");
        /* 找 `fn send(` 的函数体（不是 `send_critical` / `send_normal`）。
         *
         * ⚠ 不能写 `&src[at..at + 400]` —— 源码里有中文（3 字节 UTF-8），
         * 固定字节偏移可能落在字符中间，直接 panic。这里按"下一个顶层 `}`"
         * 截断，天然落在 ASCII 边界上。 */
        let at = src.find("fn send(e: Ev)").expect("找不到 fn send(e: Ev)");
        let tail = &src[at..];
        let body = &tail[..tail.find("\n}\n").unwrap_or(tail.len())];
        assert!(
            body.contains("Ev::Down(..) | Ev::Up(..)"),
            "`send` 必须保留 `Ev::Down(..) | Ev::Up(..)` 这条分流判据 —— \
             少了它，鼠标手势就会回到那条会被灌满的有界通道上"
        );
        assert!(
            body.contains("send_critical(e)") && body.contains("send_normal(e)"),
            "`send` 必须把关键事件交给 `send_critical`、其余交给 `send_normal`"
        );
        /* 关键通道必须是无界的 `Sender`（`send` 永不阻塞）。 */
        assert!(
            src.contains("Mutex<Option<Sender<Ev>>>"),
            "关键通道必须是无界 `Sender` —— 换成有界 `SyncSender` 的话，\
             满了要么阻塞钩子（撞 300ms 超时、钩子被系统静默摘掉），\
             要么还是得丢（等于没修）"
        );
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Ev {
    /// 左键按下。字段 `(x, y, 时刻, 此刻是否按着 Ctrl)`。
    ///
    /// 为什么 ctrl 要在钩子里取：见 `KeyDown` 的注释 —— 消费线程是异步的，
    /// 等它排到这条鼠标事件时用户可能已经把 Ctrl 松开了。触发方式 =「按住
    /// Ctrl 才弹」时，这一位就是唯一可靠的判据（v2.14.0）。
    ///
    /// ⚠ v3.0.9：**「起点是不是文字表面」不再在钩子回调里判**。
    /// `win::text_surface_at` 要 `GetGUIThreadInfo` 等跨线程查询，目标线程
    /// 卡死时能把低级钩子回调拖过 300ms 的 `LowLevelHooksTimeout` ——
    /// 后果是系统静默摘钩、用户侧表现为"划词突然失灵，重启才好"。
    /// 现在改为消费线程在 `Ev::Up` 需要兜底判据时用起点 `(sx, sy)` 现算
    /// （见 main.rs 的 `ok_sel`）。该值只服务"取词全失败也弹条"的兜底，
    /// 晚几毫秒算不影响语义。
    Down(i32, i32, u32, bool),
    /// 左键抬起。字段 `(x, y, 时刻, 此刻是否按着 Ctrl, 最大位移dx, 最大位移dy)`。
    ///
    /// v3.0.9：最大拖动位移改在**钩子里、`Up` 发出之前**当场 `take_move_max()`
    /// 取走并塞进事件（见 `take_move_max` 的注释）。消费线程只读事件里这个
    /// 快照，不再自己去摸全局原子量，跨手势竞态因此消失。
    Up(i32, i32, u32, bool, u32, u32),
    /// 键盘按下。
    ///
    /// 字段：`(vk, 剪贴板序号, ctrl, alt, shift, win, 是不是我们自己注入的)`
    ///
    /// 为什么要在钩子里就把**序号**取下来：低级键盘钩子的回调是在按键进入目标
    /// 线程消息队列**之前**跑的，此刻用户这次 Ctrl+C 还没生效，序号是"复制前"
    /// 的值。等事件排到消费线程再取就晚了 —— 目标程序可能已经写好了剪贴板，
    /// 前后一比永远相等，正确复制反而会被判成"没选中"。
    ///
    /// 为什么连**修饰键状态**也一起取下来：消费线程是异步的，等它排到这条事件时，
    /// 用户可能已经把 Ctrl 松开了。原来在消费线程里调 `ctrl_down()` 就会读到 false
    /// → Ctrl+C 判定失败 → 横条不弹。钩子回调是在按键生效那一刻同步执行的，
    /// 此刻的修饰键状态才是"用户按下这个键时"的真实状态。
    ///
    /// 为什么还要一个"是不是我们自己注入的"标记：取词时要模拟一次 Ctrl+C，
    /// 那次注入绝不能被当成用户按的。靠 `dwExtraInfo` 里的暗号
    /// （`win::SELF_INJECT_TAG`）一锤定音 —— 比"时间窗"靠谱，不会误吞第三方
    /// 工具发的 Ctrl+C（用户报过"概率性唤不出来"，就是时间窗误吞造成的）。
    KeyDown(u32, u32, bool, bool, bool, bool, bool),
    /// 键盘抬起。
    ///
    /// 专门为 OCR 框选遮罩的 Esc 兜底：遮罩窗口虽然 `.focused(true)`，但 WebView2
    /// 拿到键盘焦点常有几十毫秒的延迟，用户一进框选就按 Esc 有可能落不到页面里
    /// （页面 keydown 收不到 → 遮罩不关 → 满屏点不动）。所以除了页面自己听
    /// keydown，全局钩子这里也听一份，双保险。
    ///
    /// 用**抬起**而不是按下：按下大多被页面先吃掉了，抬起事件几乎总是能到，
    /// 两个都听会在一次按键里触发两遍取消（虽然幂等，但日志会重复）。
    KeyUp(u32),
    /// 右键按下。
    ///
    /// 为什么不用网页的 `contextmenu` 事件：横条窗口是 WS_EX_NOACTIVATE 的
    /// 无激活浮层，WebView2 在有些情况下压根不往页面派发 contextmenu，
    /// 右键会"点了没反应"或弹出 Edge 自带的菜单。改成从全局钩子驱动，
    /// 只要落点在横条上就自己开菜单，行为完全可控。
    RDown(i32, i32),
}

/// 事件 channel 的容量（v3.0.5）。
///
/// 256 条够用：一次正常手势只有 `Down` + `Up` 两条，一次按键是 `KeyDown` +
/// `KeyUp` 两条；256 条意味着消费线程能卡住**几十秒**都不丢事件。再大没有
/// 意义（真卡那么久早该丢了），再小则会把"取词流程慢一点"变成"事件被丢"。
pub const CHANNEL_CAP: usize = 256;

static TX: Mutex<Option<SyncSender<Ev>>> = Mutex::new(None);

/// `Down` / `Up` 专用通道（v3.0.6）。
///
/// # 为什么必须和普通事件分开
///
/// v3.0.5 把全部事件塞进**一条**有界通道（`CHANNEL_CAP` = 256），满了就
/// `try_send` 丢弃 —— 这对 `KeyDown` / `KeyUp` / `RDown` 是对的（丢一条只是
/// 少一次响应，用户察觉不到），但对 `Down` / `Up` 是**灾难**：
///
///   · `Down` 丢了 → 消费线程的 `down` 还是 `None` → 紧接着的 `Up` 走
///     `moved_far = false` 分支 → **整次划词被否掉**，用户看到"划了没反应"；
///   · `Up` 丢了 → `down` 永远不被 `take()`，之后每次 `Down` 都会把上一轮的
///     起点覆盖掉，手势状态彻底错乱；
///   · **而且那次丢弃连日志都不会有**：`main.rs` 的记账写在 `Ev::Down` 分支里，
///     要等**下一次成功的 Down** 才会报"累计丢弃 N 条"。也就是说用户连
///     "我划词失灵了"这件事都看不到任何痕迹。
///
/// 消费线程被拖住（取词流程读剪贴板、模拟 Ctrl+C、等 OCR，单次能到几十秒）
/// 时，键盘事件（`KeyDown`/`KeyUp`，尤其是按住 Ctrl 时的自动重复）会把 256
/// 条的队列**灌满**，于是下一次鼠标手势的 `Down`/`Up` 就被键盘事件挤掉了。
///
/// # 为什么用**无界** `Sender` 而不是"容量 8 的有界通道"
///
/// 无界 `Sender::send` **永不阻塞**，正好满足"钩子回调绝不能阻塞"这条硬约束
/// （阻塞 = 撞 300ms `LowLevelHooksTimeout` = 钩子被系统静默摘掉）。
///
/// 而无界会不会把 v3.0.5 那个"内存无上限增长"的问题带回来？**不会**：
/// v3.0.5 那个问题的元凶是 `WM_MOUSEMOVE`（1000Hz 高刷鼠标 = 每秒上千条），
/// 而 `Move` 在 v3.0.5 已经**彻底不进 channel** 了（改成 `fetch_max` 记最大位移）。
/// 剩下 `Down` / `Up` 是**人手速度**：一次手势只有 2 条，一秒最多几次手势。
/// 就算消费线程卡死 60 秒，积压也就几百条 × 24 字节 ≈ 几 KB。
///
/// "容量 8 的有界通道"在极端情况下（消费线程卡死期间用户连划 4 次以上）**仍会满**，
/// 满了照样得丢 —— 那就没真正修掉这个 bug。所以这里用无界。
static TX_CRIT: Mutex<Option<Sender<Ev>>> = Mutex::new(None);

/// 因为 channel 满而**被丢掉**的事件数（v3.0.5）。
///
/// ⚠ 钩子回调里**只加计数、不写日志**：`win::log` 是文件 I/O，跑在系统输入
/// 关键路径上会撞 300ms 的 `LowLevelHooksTimeout`，后果是钩子被系统静默摘掉。
/// 由消费线程在 `Ev::Down` **和 `Ev::Up`** 分支里 `dropped_events()` 顺手看一眼、
/// 变了才记一行（v3.0.6 补了 `Up`：只记 `Down` 的话，丢的是 `Down` 自己时
/// 那次丢弃要等下一次成功的 `Down` 才报得出来）。
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// 累计被丢弃的事件数（给消费线程记账用）。
pub fn dropped_events() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// `Down` / `Up` 走专用无界通道（v3.0.6），其余事件继续走有界通道。
///
/// 拆成两个函数是为了让"关键事件永不丢"这条在代码结构上一眼可见 ——
/// `send` 里那句 `matches!` 就是这个 bug 的全部修法。
fn send(e: Ev) {
    if matches!(e, Ev::Down(..) | Ev::Up(..)) {
        send_critical(e);
    } else {
        send_normal(e);
    }
}

/// 关键事件（`Down` / `Up`）：无界通道，**永不阻塞、永不丢弃**。
///
/// 无界 `Sender::send` 只做一次节点分配 + 一把内部锁，不会阻塞，
/// 所以放在钩子回调里是安全的（见 `TX_CRIT` 的注释）。
fn send_critical(e: Ev) {
    if let Ok(g) = TX_CRIT.lock() {
        if let Some(tx) = g.as_ref() {
            // `Err` 只可能是 `Disconnected`（消费线程已退出）—— 进程都要没了。
            let _ = tx.send(e);
        }
    }
}

/// 普通事件（`KeyDown` / `KeyUp` / `RDown`）：有界通道，满了丢弃并计数。
fn send_normal(e: Ev) {
    if let Ok(g) = TX.lock() {
        if let Some(tx) = g.as_ref() {
            // ⚠ v3.0.5：必须 `try_send`，不能用 `send` —— `SyncSender::send`
            // 在队列满时会**阻塞**，而这里是低级钩子回调，阻塞 = 撞 300ms 超时
            // = 钩子被系统摘掉且不通知我们。满了就丢、记数，交给消费线程去说。
            if let Err(TrySendError::Full(_)) = tx.try_send(e) {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
            // `Disconnected`（消费线程已退出）不用管：进程都要没了。
        }
    }
}

/* ── 拖动轨迹（v3.0.5：不进 channel） ───────────────────────────────
 *
 * 消费线程对 `Move` 的全部需求只有一句：`Ev::Up` 时判断
 * "这次手势里有没有哪一刻离起点超过 4px"（`dragging` 只在 `Ev::Up` 被读一次，
 * 见 main.rs 的 `let was = dragging || moved_far;`）。
 *
 * 所以不必把上千条坐标搬过去 —— 在钩子里用 `fetch_max` 记**最大位移**即可：
 *   · 零 channel 压力、零堆分配（原来每条 Move 都要抢 `TX` 的 Mutex + 分配节点）；
 *   · 语义与原来**完全等价**（"有没有超过 4px" 就是 "max 位移 > 4"）；
 *   · 而且更可靠：原来 Move 被系统合并/丢失时 `dragging` 会恒 false
 *     （r93 专门修过这个"快速划不弹"的 bug），最大值不会丢。
 *
 * ⚠ 顺序：钩子在 `WM_LBUTTONDOWN` 先 `note_down`（清零 + 记起点）再 `send(Down)`；
 * 之后所有 Move 都 `fetch_max` 进来；消费线程收到 `Ev::Up`（排在最后一条 Move
 * 之后）时 `take_move_max()`。所以不存在"读到上一次手势的残留"。
 */
static DOWN_X: AtomicU32 = AtomicU32::new(0);
static DOWN_Y: AtomicU32 = AtomicU32::new(0);
static MAX_DX: AtomicU32 = AtomicU32::new(0);
static MAX_DY: AtomicU32 = AtomicU32::new(0);

/// 左键按下：记下起点并把上一轮的最大位移清零。
fn note_down(x: i32, y: i32) {
    DOWN_X.store(x as u32, Ordering::Relaxed);
    DOWN_Y.store(y as u32, Ordering::Relaxed);
    MAX_DX.store(0, Ordering::Relaxed);
    MAX_DY.store(0, Ordering::Relaxed);
}

/// 拖动中的一帧：把"离起点多远"并进最大值里（只增不减）。
fn note_move(x: i32, y: i32) {
    let dx = (x - DOWN_X.load(Ordering::Relaxed) as i32).unsigned_abs();
    let dy = (y - DOWN_Y.load(Ordering::Relaxed) as i32).unsigned_abs();
    MAX_DX.fetch_max(dx, Ordering::Relaxed);
    MAX_DY.fetch_max(dy, Ordering::Relaxed);
}

/// 取走本次手势的最大位移 `(dx, dy)`（像素），并清零。
///
/// **钩子线程在 `WM_LBUTTONUP` 里、`send(Up)` 之前调它**，把结果作为
/// `Ev::Up` 的最后两个字段交给消费线程。返回的是**绝对值**，
/// 判据 `(dx > 4 || dy > 4)` 与旧代码 `(x - dx).abs() > 4 || (y - dy).abs() > 4`
/// 逐字等价。
///
/// # v3.0.9：跨手势窄竞态已消除
///
/// v3.0.6 记录过一个窗口：消费线程处理手势 A 的 `Up` 时才 `take_move_max()`，
/// 而钩子线程可能已经为手势 B 的 `Down` 调过 `note_down` 把原子量清零 ——
/// 手势 A 的拖拽判定就被读成 false。
///
/// 现在 `swap` 发生在**钩子线程里、`Up` 入队之前**：钩子回调单线程按序执行，
/// 手势 A 的 `Up` 与手势 B 的 `Down` 之间有严格的先后，快照一旦塞进事件就
/// 只属于那一轮。消费线程再晚处理，读到的都是 A 自己的值。
pub fn take_move_max() -> (u32, u32) {
    (
        MAX_DX.swap(0, Ordering::Relaxed),
        MAX_DY.swap(0, Ordering::Relaxed),
    )
}

const LLMHF_INJECTED: u32 = 0x0000_0001;

/// 平时一定要挡掉「被程序注入」的输入（否则别的自动化工具一动鼠标就会误弹）。
/// 只有做自动化测试时用 QS_ALLOW_INJECTED=1 放开。
fn allow_injected() -> bool {
    static ALLOW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ALLOW.get_or_init(|| {
        /* ⚠ 便携测试版**一律放开**。
         *
         * 实测踩到的坑：在虚拟机 / 远程桌面 / 虚拟鼠标设备这类环境下，
         * **真实的物理鼠标输入也会被打上 LLMHF_INJECTED 标记**。
         * 一旦按原来的规则过滤，钩子里所有事件都被丢掉 ——
         * 表现就是"选中文字永远不弹"，而且日志里看不出任何异常
         * （因为过滤发生在 send 之前，连 mouseup 都不会记）。
         *
         * 键盘那条路原版本就因为同样的理由放开了（见 keyboard_proc 的注释：
         * 第三方工具发的 Ctrl+C 也要能触发），鼠标这里同理。
         *
         * 代价：别的自动化工具动鼠标时可能误触发。对测试版来说这个代价可接受，
         * 总比"功能完全不可用"强。 */
        if crate::QS_LITE_PORTABLE {
            return true;
        }
        /* ⚠ v3.0.5：收进 `win::test_escape_flag` 的门 —— **release 构建下失效**。
         *
         * 放开"被注入的鼠标事件"意味着任何能调 SendInput 的进程都能凭空
         * 触发一次划词取词（进而模拟复制、往用户焦点窗口发按键）。以前这条
         * 在正式版里也是活的。自动化测试用 debug 构建跑，不受影响。 */
        crate::win::test_escape_flag("QS_ALLOW_INJECTED")
    })
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = win::ll_mouse(l);
        {
            let msg = w.0 as u32;
            if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP {
                /* v2.23.35：改成 `trace`（默认不落盘）。
                 *
                 * 钩子回调在**系统输入的关键路径**上：每次点击都拼三四个
                 * `format!`、还调一次 `win::ctrl_down()`，纯属给关键路径加负担；
                 * 一天下来还能把 log.txt 刷到几 MB，把真正有用的结论行淹掉。
                 * 这次点击的结论（弹没弹、为什么没弹）在 `start_capture:` 那几行里
                 * 已经有了，原始事件流水只在排查时需要（`QS_TRACE=1`）。
                 *
                 * ⚠ 门槛必须放在**调用点**：`trace` 内部虽然会立刻返回，但
                 *   `&format!(...)` 在传参之前就求值了 —— 关着的时候那笔开销
                 *   一点没省。 */
                if win::trace_on() {
                    win::trace(&format!(
                        /* `ctrl=` 是 v2.14.0 加的：触发方式选「按住 Ctrl 才弹」时，
                         * 用户报"按着 Ctrl 也不弹"第一件要确认的就是**钩子当时读到
                         * 的修饰键到底是什么** —— 没有这一位只能靠猜。 */
                        "hook: mouse {:?} at ({}, {}) injected={} ctrl={} allow={}",
                        if msg == WM_LBUTTONDOWN { "DOWN" } else { "UP" },
                        info.pt.x,
                        info.pt.y,
                        info.flags & LLMHF_INJECTED != 0,
                        win::ctrl_down(),
                        allow_injected()
                    ));
                }
            }
        }
        if allow_injected() || info.flags & LLMHF_INJECTED == 0 {
            let msg = w.0 as u32;
            match msg {
                WM_LBUTTONDOWN => {
                    /* ⚠ v3.0.5：起点要在 `send(Down)` **之前**记好，
                     * 否则消费线程可能先收到 Down、钩子才把上一轮的最大位移清掉。 */
                    note_down(info.pt.x, info.pt.y);
                    /* v3.0.9：钩子回调里只做**廉价**的事（记起点、读修饰键、
                     * 入队）。`text_surface_at` 之类的跨线程查询已移到消费线程。 */
                    send(Ev::Down(info.pt.x, info.pt.y, info.time, win::ctrl_down()));
                }
                WM_LBUTTONUP => {
                    // 快照必须在这里、`Up` 入队之前取走（见 take_move_max 的注释）。
                    let (mdx, mdy) = take_move_max();
                    send(Ev::Up(
                        info.pt.x,
                        info.pt.y,
                        info.time,
                        win::ctrl_down(),
                        mdx,
                        mdy,
                    ));
                }
                /* ⚠ 鼠标移动**只在左键按着的时候**才处理。
                 *
                 * 钩子回调跑在系统输入链路上，有 LowLevelHooksTimeout（默认
                 * 300ms）盯着：超时系统会把钩子**摘掉**且不通知我们。
                 * 而 WM_MOUSEMOVE 在 1000Hz 的高刷鼠标上是每秒上千条。
                 *
                 * v3.0.5：这里不再往 channel 里塞 `Ev::Move` 了 —— 消费线程
                 * 只需要"最大拖动位移"这一个数，改成 `fetch_max` 记在原子里
                 * （见文件头那段说明）。左键没按下时的移动一律不处理。 */
                WM_MOUSEMOVE => {
                    if win::left_down() {
                        note_move(info.pt.x, info.pt.y);
                    }
                }
                // ⚠ 只在 **DOWN** 时发 RDown。以前 DOWN / UP 都发 —— 结果菜单在
                //   按下时打开、松开时又收到一次 RDown，前端先藏菜单再查重，
                //   150ms 内命中查重就不再重开 → 用户看到「按住才有菜单、
                //   一松开就没了」（真实反馈）。UP 一律忽略。
                //   至于「别的鼠标钩子会吃掉 WM_RBUTTONDOWN」的兜底：那是
                //   spawn_rbutton_watch 轮询线程的职责（只在按下沿触发），
                //   不需要 UP 来补。
                WM_RBUTTONDOWN => send(Ev::RDown(info.pt.x, info.pt.y)),
                // 其余（中键滚动 / 双击 / 各种扩展消息）：**不进日志**。
                // 以前每个滚轮事件都 format! 一行写进队列，滚一下就是几十条；
                // 真正要排查时反而把有用的日志淹了。
                _ => {}
            }
        }
    }
    win::call_next(code, w, l)
}

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = win::ll_keyboard(l);
        /* ⚠ 键盘这里**故意不过滤"被注入"的按键**（鼠标那边才过滤）。
         *
         * 用户明确要求：**第三方软件（AutoHotkey、宏工具、某些键盘驱动）发出的
         * Ctrl+C 也要能把横条叫出来**。这类工具一律走 SendInput / keybd_event，
         * 系统会给它们打上 LLKHF_INJECTED 标记；一旦照旧一律丢弃，用户那条路
         * 就永远哑火 —— 他的原话是"这个功能还没有"。
         *
         * 那"我们自己注入的 Ctrl+C"（取词时模拟复制）怎么办？—— 由
         * `win::is_self_injected_ctrl_c()` 那块 400ms 的牌子兜住：
         * 消费线程看到牌子立着就跳过，不会造成"空白处拖一下也弹条"的误判。
         *
         * 鼠标那条路仍然保留过滤：截图/拖拽类工具动一下鼠标就触发取词会很吵，
         * 而且用户没有提出这类需求。 */
        {
            let msg = w.0 as u32;
            if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                /* v2.23.6：**先判要不要独占**。
                 * 命中就照常 `send`（本软件该响应的照常响应），但下面要
                 * `return LRESULT(1)` 把这次按键截住 —— 别的程序收不到。
                 * 顺序不能反：先 send 再判的话，这里若提前 return 就没声音了。 */
                let swallow = should_swallow_down(&info);
                // GetClipboardSequenceNumber 是个极轻的查询，不开剪贴板、不分配内存，
                // 放在钩子回调里完全安全（不会撞 LowLevelHooksTimeout）。
                // GetAsyncKeyState 同样是极轻的查询，且**此刻**读到的修饰键状态
                // 才是"用户按下这个键时"的状态（见 Ev::KeyDown 的注释）。
                /* v2.23.59：**钩子里不再碰剪贴板**（用户口径：「它会拦截复制命令」）。
                 *
                 * 这里原来在 Ctrl+C 按下时调 `clip::capture_precopy()` —— 在按键
                 * 进入目标程序**之前**打开剪贴板抢一份旧内容。问题是：
                 *   · `OpenClipboard` 是**跨进程同步**操作。别的程序正握着剪贴板
                 *     （微信、Office、各种剪贴板工具都在干这事）时，它要等；
                 *   · 低级钩子跑在**系统输入的关键路径**上，等久了轻则这次 Ctrl+C
                 *     变卡，重则撞 300ms 的 LowLevelHooksTimeout —— 钩子被系统摘掉，
                 *     而且目标程序那次"复制"也可能没写成功。
                 * 用户看到的正是「按 Ctrl+C 复制不上」。
                 *
                 * 现在这条抢跑删掉了：钩子只做纯读的 `GetAsyncKeyState` 查询，
                 * 剪贴板一律不碰。代价只有一处 —— 由 Ctrl+C 唤起的那些流程，
                 * "复制前内容"拿不到，会退回"复制后快照"（`clip::snapshot()`），
                 * 还原效果略差；但 Ctrl+C 唤起横条的功能在 v2.23.54 已经删了，
                 * 现在所有唤起路径的剪贴板里本来就还是用户自己的内容，够用。 */
                send(Ev::KeyDown(
                    info.vkCode,
                    clip::seq(),
                    win::ctrl_down(),
                    win::alt_down(),
                    win::shift_down(),
                    // Win 键也要一起报：收藏夹热键支持 win+…，而配置里存的组合键
                    // 只是要"必须带修饰键"，不带 Win 的话 win+shift+s 这类会被
                    // 当成"没按修饰键"而静默失效（设置页允许录，后端却不认）。
                    win::win_down(),
                    // 暗号对上了 = 这是软件自己为取词注入的 Ctrl+C，消费线程会跳过
                    info.dwExtraInfo == win::SELF_INJECT_TAG,
                ));
                if swallow {
                    return LRESULT(1);
                }
            } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                // 按下时吞了，抬起也要吞 —— 不然目标程序会收到一个"无故的 keyup"。
                let swallow = should_swallow_up(info.vkCode);
                send(Ev::KeyUp(info.vkCode));
                if swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    win::call_next(code, w, l)
}

/// 起一个专门跑消息循环的线程来装钩子。钩子句柄跟着线程活，不主动卸。
///
/// # 存活检测（为什么循环里还要再看一眼）
///
/// 低级钩子被系统**摘掉**是静默的：回调超时（`LowLevelHooksTimeout`，默认
/// 300ms）、或者 `GetMessageW` 返回 0/-1，都会让消息循环退出。以前这里就一句
/// `while GetMessageW(...).as_bool() {}` —— 一旦退出，钩子永远不再装回来，
/// 用户侧的表现是"用了一会儿之后划词就不灵了，重启才好"。
///
/// 现在循环退出后会重新装一次（最多 5 次），并在日志里留下痕。
///
/// # v3.0.6：多收一个 `tx_crit`
///
/// `Down` / `Up` 走独立的无界通道（见 `TX_CRIT` 的注释），所以调用方要传两个
/// 发送端过来。两个都要在**装钩子之前**装进全局槽位 —— 钩子一装上就可能立刻
/// 收到事件，那时槽位还是 `None` 的话这条事件会被静默丢掉。
pub fn spawn(tx: SyncSender<Ev>, tx_crit: Sender<Ev>) {
    if let Ok(mut g) = TX.lock() {
        *g = Some(tx);
    }
    if let Ok(mut g) = TX_CRIT.lock() {
        *g = Some(tx_crit);
    }
    std::thread::Builder::new()
        .name("qs-hooks".into())
        .spawn(|| unsafe {
            let mut attempt = 0u32;
            loop {
                attempt += 1;
                // ⚠ 成败都要记账。以前这里是 `let _mouse = ...` 静默丢弃 —— 装钩子
                // 失败（被安全软件拦、系统钩子数耗尽等）时用户侧只表现为「Ctrl+C
                // 没反应」，log.txt 里一个字不留，排查只能干猜。
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0);
                let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);
                win::log(&format!(
                    "hooks: 第 {attempt} 次安装 —— WH_MOUSE_LL {} / WH_KEYBOARD_LL {}",
                    hook_state("鼠标（划词触发）", mouse.as_ref().err()),
                    hook_state("键盘（Ctrl+C 兜底）", kb.as_ref().err()),
                ));
                let mut msg = MSG::default();
                /* GetMessageW 的返回值必须分开处理：
                 *   · > 0  正常消息；
                 *   · == 0 WM_QUIT —— 这是**我们自己要退出**（PostQuitMessage），
                 *          不能重装，否则退出流程会卡在这条线程上反复装钩子；
                 *   · == -1 出错（极少见），这时重装才有意义。 */
                let mut quit = false;
                loop {
                    let r = GetMessageW(&mut msg, None, 0, 0);
                    if r.0 == 0 {
                        quit = true;
                        break;
                    }
                    if r.0 < 0 {
                        break;
                    }
                }
                /* ⚠ 重装之前**必须显式卸载**旧钩子。
                 *
                 * `HHOOK` 是个裸句柄（没有 Drop），直接丢掉不会卸载 —— 不清就重装
                 * 会让钩子**叠加**在同一线程上：系统链里挂着两个 WH_MOUSE_LL，
                 * 每个鼠标事件都走两遍我们的回调、往 channel 里塞两份，
                 * 拖拽/取词判定跟着乱（这是我修"钩子被摘掉"时引进去的）。 */
                if let Ok(h) = mouse {
                    let _ = UnhookWindowsHookEx(h);
                }
                if let Ok(h) = kb {
                    let _ = UnhookWindowsHookEx(h);
                }
                if quit {
                    win::log("hooks: 收到 WM_QUIT，钩子线程正常退出（不再重装）");
                    return;
                }
                if attempt >= 5 {
                    win::log("hooks: 消息循环反复出错，停止重装（钩子功能可能已失效）");
                    return;
                }
                win::log("hooks: 消息循环出错，1 秒后重装");
                std::thread::sleep(std::time::Duration::from_millis(1000));
            }
        })
        .ok();
}

/// 钩子安装结果的一句人话。错误码取 HRESULT 的低 16 位（Win32 错误号）。
fn hook_state(what: &str, err: Option<&windows::core::Error>) -> String {
    match err {
        Some(e) => {
            let code = (e.code().0 as u32) & 0xFFFF;
            format!("{what}钩子装失败（错误码 0x{code:X}，对应功能不工作）")
        }
        None => format!("{what}钩子已装"),
    }
}
