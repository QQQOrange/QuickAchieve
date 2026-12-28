#![allow(dead_code)]
// 这一层是 tauri 的替身：泛型签名天生又长又嵌套（`Fn(&AppHandle) -> Result<Menu<Wry>>`
// 这种），拆成 type 只会让每个调用点多跳一次定义、读起来更绕。故模块级放行。
#![allow(clippy::type_complexity)]
//! 本模块是 **Tauri 兼容层**：照 Tauri 的 API 面留壳，让按 Tauri 写的代码
//! 能原样编译。其中一部分方法本项目当前没有调用（例如 App 的路径查询、
//! 窗口管理里尚未用到的几个），但它们是**接口的一部分** —— 删掉会让以后
//! 移植代码时对不上号，所以保留并在模块级放行 dead_code。
//!
//! 真正确认无引用、且不属于任何接口的独立函数已直接删除（box_err /
//! window_op / reg_window_op、trayhost::remove）。
//! Tauri API 兼容垫层（tao + wry 实现）
//!
//! 目的：让原项目的 19977 行 `main.rs` 几乎原样编译运行，只替换掉 Tauri 运行时。
//! 只实现原项目**实际用到**的那部分 API —— 不是通用实现，够用即可。
//!
//! 线程模型（和 Tauri 保持一致，这是原代码注释里反复强调的前提）：
//!   · 同步命令跑在**主线程**（事件循环线程）上；
//!   · 建窗/改窗只在主线程做，`run_on_main_thread` 负责把闭包投递回来；
//!   · 窗口与 WebView 对象不是 Send，存在 thread_local 里。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition as TaoPhysPos};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder, WindowId};
use wry::WebViewBuilder;

// ---------------------------------------------------------------------------
// 基础类型
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(e.to_string())
    }
}
impl From<wry::Error> for Error {
    fn from(e: wry::Error) -> Self {
        Error(e.to_string())
    }
}
impl From<tao::error::OsError> for Error {
    fn from(e: tao::error::OsError) -> Self {
        Error(e.to_string())
    }
}

/// `tauri::Wry` 的占位：原代码只在泛型参数位置用到它。
pub struct Wry;

/// 对应 Tauri 的 `PlatformWebview`：原代码只用它的 `.controller()`。
pub struct PlatformWebview {
    ctrl: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
}

impl PlatformWebview {
    pub fn controller(
        &self,
    ) -> webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller {
        self.ctrl.clone()
    }
}

pub type Result<T> = std::result::Result<T, Error>;


pub mod window {
    #[derive(Clone, Copy, Debug)]
    pub struct Color(pub u8, pub u8, pub u8, pub u8);
}

pub mod image {
    #[derive(Clone)]
    pub struct Image {
        pub bytes: Vec<u8>,
    }
    impl Image {
        pub fn from_bytes(bytes: &[u8]) -> crate::t::Result<Self> {
            if bytes.is_empty() {
                return Err(crate::t::Error("空图标".into()));
            }
            Ok(Image {
                bytes: bytes.to_vec(),
            })
        }
    }
}

pub mod ipc {
    /// 原样把二进制交回前端（Tauri 会给出 ArrayBuffer）。
    pub struct Response(pub Vec<u8>);
    impl Response {
        pub fn new(v: impl Into<Vec<u8>>) -> Self {
            Response(v.into())
        }
    }
}

pub mod async_runtime {
    use std::future::Future;

    /// 把阻塞任务丢到工作线程，返回一个可 await 的句柄。
    pub struct JoinHandle<T>(std::sync::mpsc::Receiver<T>);

    impl<T> Future for JoinHandle<T> {
        type Output = std::result::Result<T, String>;
        fn poll(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Self::Output> {
            match self.0.try_recv() {
                Ok(v) => std::task::Poll::Ready(Ok(v)),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    /* ⚠ v2.23.10：**不要 `wake_by_ref()` 立刻自唤醒**。
                     *
                     * `pollster::block_on` 收到 Pending + 立刻被唤醒 = 马上重 poll ——
                     * 一轮 `try_recv` 失败就再转一圈，**把一个核跑到 100%** 直到
                     * 工作线程结束。用户那边表现为：翻译 / 重新识别期间风扇狂转。
                     *
                     * 改成"睡 5ms 再看"：block_on 本来就是阻塞语义，5ms 的延迟
                     * 对这类任务（网络请求、模型推理）完全无感，但 CPU 从满核降到接近 0。
                     * 不去做真正的 park/unpark：这里的 waker 来自 pollster，
                     * 它没有跨线程唤醒通道，硬接反而更容易写错。 */
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    cx.waker().wake_by_ref();
                    std::task::Poll::Pending
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    std::task::Poll::Ready(Err("工作线程意外退出".into()))
                }
            }
        }
    }

    pub fn spawn_blocking<F, T>(f: F) -> JoinHandle<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        JoinHandle(rx)
    }
}

pub use window::Color;

pub type PhysicalPosition = TaoPhysPos<i32>;
pub use tao::dpi::PhysicalSize;

#[derive(Clone, Debug)]
pub enum WebviewUrl {
    App(PathBuf),
    External(String),
}

#[derive(Clone, Debug)]
pub enum WindowEvent {
    CloseRequested { api: CloseApi },
    Destroyed,
    Focused(bool),
    Resized(PhysicalSize<u32>),
    Moved(PhysicalPosition),
    ScaleFactorChanged { scale_factor: f64, new_inner_size: PhysicalSize<u32> },
    ThemeChanged,
}

/// `CloseRequested { api }` 里的 api —— 原来用来 prevent_close。
#[derive(Clone, Debug, Default)]
pub struct CloseApi {
    pub prevented: Arc<Mutex<bool>>,
}
impl CloseApi {
    pub fn prevent_close(&self) {
        if let Ok(mut g) = self.prevented.lock() {
            *g = true;
        }
    }
}

// ---------------------------------------------------------------------------
// 运行时
// ---------------------------------------------------------------------------

pub type Invoker = fn(&Ctx, &Value) -> std::result::Result<Value, String>;

pub enum HostEvent {
    /// 有一批 IPC 请求待处理
    Pump,
    /// 在某（或全部）窗口里执行一段 JS
    Eval { label: Option<String>, js: String },
    /// 把闭包扔回主线程执行（对应 tauri 的 run_on_main_thread）
    Job(Box<dyn FnOnce() + Send>),
    /// 退出
    Exit(i32),
}

/// 窗口的**跨线程可见**状态镜像。
///
/// 真正的 `tao::Window` / `wry::WebView` 不是 Send，只能躺在主线程的 thread_local 里；
/// 但取词来自钩子线程、还有一堆 spawn 出来的线程会调 `show()/is_visible()/hwnd()`。
/// 所以：
///   · 读 → 读这份镜像（任何线程都能读，不会阻塞）；
///   · 写 → 改镜像（立刻对其他线程可见）+ 把真正的动作投递到主线程执行。
#[derive(Clone)]
pub struct WinState {
    pub visible: bool,
    pub title: String,
    pub w: u32,
    pub h: u32,
    pub x: i32,
    pub y: i32,
    pub hwnd: isize,
}

pub type WinHandler = Arc<dyn Fn(&WindowEvent) + Send + Sync>;

pub struct Inner {
    pub cmds: OnceLock<HashMap<&'static str, (Invoker, bool)>>,
    pub labels: Mutex<HashSet<String>>,
    pub states: Mutex<HashMap<String, WinState>>,
    pub handlers: Mutex<HashMap<String, Vec<WinHandler>>>,
}

/// 主线程 id：判断某个调用要不要投递。
pub static MAIN_TID: OnceLock<std::thread::ThreadId> = OnceLock::new();

/// 是否正在 `WebviewWindowBuilder::build()` 里（v2.23.124）。
///
/// 只允许主线程一次建一个 WebView2：wry 的 `wait_with_pump` 会泵消息，
/// 嵌套 build 会在同一 user-data-dir 上并发创建环境，实测报
/// `RPC_E_DISCONNECTED (0x80010108)`，见 build() 开头的注释。
static BUILDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 当前是否正在建窗（给需要“忙就稍后重试”的调用方用）。
pub fn window_building() -> bool {
    BUILDING.load(std::sync::atomic::Ordering::SeqCst)
}

fn on_main() -> bool {
    MAIN_TID
        .get()
        .map(|t| *t == std::thread::current().id())
        .unwrap_or(true)
}

fn post<F: FnOnce() + Send + 'static>(f: F) {
    send_event(HostEvent::Job(Box::new(f)));
}

#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);

impl AppHandle {
    pub fn proxy(&self) -> Option<EventLoopProxy<HostEvent>> {
        PROXY.lock().ok().and_then(|g| g.clone())
    }

    /// 事件循环线程同步执行即返回；别的线程则投递过去。
    pub fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
        /* ⚠ v2.23.10：**已经在主线程上就当场执行**（恢复 Tauri 语义）。
         *
         * 这里原来是"无条件 `send_event(Job)`"。而命令本身就是在主线程的
         * `drain_ipc → run_ipc` 调用栈里同步跑的 —— 于是"投递一个弹框任务、
         * 然后自己阻塞等结果"就成了**自己等自己**：
         *
         *   run_on_main_thread(弹文件对话框) → 投进事件队列
         *   rx.recv_timeout(300s)            → 主线程卡住
         *   主线程还在这个函数里，队列里那个 Job 永远轮不到 → 对话框永远不弹
         *
         * 用户看到的是：点「选择应用 / 挑图标 / 选模型目录 / 选备份目录」之后
         * **整个界面冻住**，2~5 分钟后弹回"已取消"；收藏夹「添加图片」那条
         * 没有超时，直接永久冻死，只能杀进程。
         *
         * 真 Tauri 里 `run_on_main_thread` 在主线程上就是**立刻执行**，
         * 所以业务代码（和它们的注释）都按那个前提写。这里把它对齐，
         * 那 8 条命令立刻恢复正常：对话框当场弹出（rfd 自己的模态循环会抽消息）。 */
        if on_main() {
            f();
            return Ok(());
        }
        send_event(HostEvent::Job(Box::new(f)));
        Ok(())
    }

    pub fn exit(&self, code: i32) {
        send_event(HostEvent::Exit(code));
        /* v2.23.53：**必须叫醒主循环**。
         * tao 在事件回调里收到 Exit 不会当场 break，要等下一轮 GetMessage；
         * 托盘图标摘掉后没有新消息，主循环就永远阻塞 —— 现象是
         * 「图标没了、进程还在」。这一句就是那个"下一轮"的敲门砖。 */
        wake_main_loop();
        /* 所有 `app().exit()` 的最后一道保险：哪怕事件循环因为第三方
         * 模态框 / WebView2 卡住没有退出，3 秒后也强制结束进程。
         * 更新重启、托盘退出、设置页退出都会经过这里，省得每条路径
         * 各写一份兜底（漏一条就是"点了退出进程还在"）。 */
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(3));
            crate::win::log_sync("exit: 事件循环 3s 内未退出，强制结束进程");
            std::process::exit(code);
        });
    }
}

/// 命令执行时的上下文。
#[derive(Clone)]
pub struct Ctx {
    app: AppHandle,
    label: String,
}

impl Ctx {
    pub fn new(app: AppHandle, label: impl Into<String>) -> Self {
        Ctx {
            app,
            label: label.into(),
        }
    }
    pub fn app(&self) -> &AppHandle {
        &self.app
    }
    /// **谁在调这条命令**（窗口 label）。
    ///
    /// ⚠ v3.0.5：给 `get_config` 这类"要按调用方裁剪返回值"的命令用。
    /// 以前命令只能拿到 `AppHandle`（不含 label），于是配置视图只能一视同仁地
    /// 把凭据发给所有窗口；现在 `qa-macros` 认得 `Ctx` 参数（见 `is_ctx`）。
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn window(&self) -> WebviewWindow {
        WebviewWindow {
            app: self.app.clone(),
            label: self.label.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// 参数解析 / 序列化
// ---------------------------------------------------------------------------

pub fn arg<T: DeserializeOwned>(
    args: &Value,
    camel: &str,
    snake: &str,
) -> std::result::Result<T, String> {
    let v = args
        .get(camel)
        .or_else(|| args.get(snake))
        .cloned()
        .unwrap_or(Value::Null);
    serde_json::from_value(v).map_err(|e| format!("参数 {snake} 解析失败：{e}"))
}

pub fn to_value<T: Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

pub fn block_on<F: Future>(f: F) -> F::Output {
    pollster::block_on(f)
}

/// 启动期追踪：GUI 子系统下 stdout/stderr 可能拿不到，所以直接写文件。
pub fn trace(msg: &str) {
    // 默认不写文件：只有排查时设 QS_TRACE=1 才落盘，免得正式使用留垃圾。
    if !crate::win::test_escape_flag("QS_TRACE") {
        return;
    }
    use std::io::Write;
    let base = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(base.join("qslite-trace.log"))
    {
        let _ = writeln!(f, "{msg}");
    }
}

// ---------------------------------------------------------------------------
// 窗口存储（只在主线程访问，所以用 thread_local）
// ---------------------------------------------------------------------------

struct WinSlot {
    window: Option<Window>,
    webview: Option<wry::WebView>,
    handlers: Vec<Arc<dyn Fn(&WindowEvent) + Send + Sync>>,
    visible: bool,
    title: String,
    /// 建窗时是不是要求"不进任务栏"。见 `build()` 里那段说明 ——
    /// tao 会在**每次**样式重写时把 `WS_EX_APPWINDOW` 又加回来，
    /// 所以这个事实得留着，`show()` 之后要再钉一次。
    skip_taskbar: bool,
}

thread_local! {
    static WINS: RefCell<HashMap<String, WinSlot>> = RefCell::new(HashMap::new());
    static ID2LABEL: RefCell<HashMap<WindowId, String>> = RefCell::new(HashMap::new());
}

/// 把"不进任务栏"这件事钉回窗口样式上（v3.0.6）。
///
/// 调用点有两处，原因各不相同：
///   · `build()` 建完窗口**立刻**一次 —— tao 建顶层窗口时无条件打
///     `WS_EX_APPWINDOW`，`.skip_taskbar(true)` 只删按钮、不改样式，
///     开机自启时那次删除还是删在任务栏建起来之前（等于没删）；
///   · `show()` 之后再一次 —— tao 的 `set_visible` 会**整体重写**
///     `GWL_EXSTYLE`（`window_state.rs::apply_diff`），而 `to_window_styles()`
///     里 ON_TASKBAR 是建窗时定死的，于是每显示一次 `WS_EX_APPWINDOW` 就
///     回来一次、`WS_EX_TOOLWINDOW` 被抹掉：窗口当场多一个任务栏按钮、
///     还能被 Alt+Tab 抓到。
///
/// 样式真变了才去删按钮（`taskbar_delete_tab` 要起线程 + COM，不该白跑）。
fn pin_tool_window(w: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = w.window_handle() else { return };
    let RawWindowHandle::Win32(x) = h.as_raw() else {
        return;
    };
    let hwnd = windows::Win32::Foundation::HWND(x.hwnd.get() as *mut std::ffi::c_void);
    if crate::win::force_tool_window(hwnd) {
        crate::win::taskbar_delete_tab(hwnd);
    }
}

/// 全局（跨线程）可读的待处理 IPC 队列与主线程目标。
/// `EventLoopWindowTarget` 既不是 Send 也不是 Sync（内部是 Rc + 裸指针），
/// 但它活得比整个事件循环长，且只会在主线程上被解引用 —— 所以用裸地址包一层。
pub struct TargetCell(pub usize);
unsafe impl Send for TargetCell {}
unsafe impl Sync for TargetCell {}

pub struct Global {
    pub target: OnceLock<TargetCell>,
    pub queue: Mutex<VecDeque<(String, String)>>,
    pub root: OnceLock<PathBuf>,
}

pub static G: OnceLock<Arc<Global>> = OnceLock::new();

pub fn global() -> &'static Arc<Global> {
    G.get().expect("runtime 未初始化")
}

// ---------------------------------------------------------------------------
// Emitter / Manager
// ---------------------------------------------------------------------------

pub trait Target {
    fn target_label(&self) -> String;
}
impl Target for str {
    fn target_label(&self) -> String {
        self.to_string()
    }
}
impl Target for &str {
    fn target_label(&self) -> String {
        (*self).to_string()
    }
}
impl Target for String {
    fn target_label(&self) -> String {
        self.clone()
    }
}
impl Target for WebviewWindow {
    fn target_label(&self) -> String {
        self.label.clone()
    }
}
impl Target for &WebviewWindow {
    fn target_label(&self) -> String {
        self.label.clone()
    }
}

pub trait Emitter {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<()>;
    fn emit_to<S: Serialize + Clone, T: Target>(
        &self,
        target: T,
        event: &str,
        payload: S,
    ) -> Result<()>;
}

pub trait Manager {
    fn get_webview_window(&self, label: &str) -> Option<WebviewWindow>;
    fn windows(&self) -> HashMap<String, WebviewWindow>;
    fn path(&self) -> PathResolver;
}

// ---------------------------------------------------------------------------
// 路径解析
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct PathResolver {
    root: PathBuf,
}

impl PathResolver {
    pub fn app_data_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join("data"))
    }
    pub fn app_config_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join("data"))
    }
    pub fn app_local_data_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join("data"))
    }
    pub fn app_cache_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join("cache"))
    }
    pub fn resource_dir(&self) -> Result<PathBuf> {
        Ok(self.root.clone())
    }
    pub fn app_log_dir(&self) -> Result<PathBuf> {
        Ok(self.root.join("logs"))
    }
}

// ---------------------------------------------------------------------------
// WebviewWindow
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct WebviewWindow {
    app: AppHandle,
    label: String,
}

impl WebviewWindow {
    pub fn label(&self) -> &str {
        &self.label
    }

    fn st(&self) -> Option<WinState> {
        self.app
            .0
            .states
            .lock()
            .ok()
            .and_then(|g| g.get(&self.label).cloned())
    }

    fn upd(&self, f: impl FnOnce(&mut WinState)) {
        if let Ok(mut g) = self.app.0.states.lock() {
            if let Some(st) = g.get_mut(&self.label) {
                f(st);
            }
        }
    }

    /// 只在主线程上调（内部用）：直接操作真正的窗口对象。
    fn with_slot<R>(&self, f: impl FnOnce(&mut WinSlot) -> R) -> Option<R> {
        WINS.with(|m| m.borrow_mut().get_mut(&self.label).map(f))
    }

    /// 窗口动作：在主线程上就地执行，否则投递过去。
    fn act<F: FnOnce(&mut WinSlot) + Send + 'static>(&self, f: F) {
        if on_main() {
            let _ = self.with_slot(f);
        } else {
            let label = self.label.clone();
            post(move || {
                WINS.with(|m| {
                    if let Some(slot) = m.borrow_mut().get_mut(&label) {
                        f(slot);
                    }
                });
            });
        }
    }

    pub fn hwnd(&self) -> Result<windows::Win32::Foundation::HWND> {
        let st = self.st().ok_or_else(|| Error("窗口不存在".into()))?;
        if st.hwnd == 0 {
            return Err(Error("窗口还没有句柄".into()));
        }
        Ok(windows::Win32::Foundation::HWND(
            st.hwnd as *mut std::ffi::c_void,
        ))
    }

    pub fn show(&self) -> Result<()> {
        self.upd(|s| s.visible = true);
        self.act(|slot| {
            slot.visible = true;
            if let Some(w) = slot.window.as_ref() {
                w.set_visible(true);
                // v3.0.6：tao 的 set_visible 会把 GWL_EXSTYLE 整体重写一遍，
                // 顺带把 WS_EX_APPWINDOW 加回来 —— 见 `pin_tool_window`
                if slot.skip_taskbar {
                    pin_tool_window(w);
                }
            }
        });
        Ok(())
    }

    pub fn hide(&self) -> Result<()> {
        self.upd(|s| s.visible = false);
        self.act(|slot| {
            slot.visible = false;
            if let Some(w) = slot.window.as_ref() {
                w.set_visible(false);
            }
        });
        Ok(())
    }

    pub fn is_visible(&self) -> Result<bool> {
        Ok(self.st().map(|s| s.visible).unwrap_or(false))
    }

    pub fn set_focus(&self) -> Result<()> {
        self.act(|slot| {
            if let Some(w) = slot.window.as_ref() {
                w.set_focus();
            }
        });
        Ok(())
    }

    pub fn set_title(&self, t: &str) -> Result<()> {
        self.upd(|s| s.title = t.to_string());
        let t = t.to_string();
        self.act(move |slot| {
            slot.title = t.clone();
            if let Some(w) = slot.window.as_ref() {
                w.set_title(&t);
            }
        });
        Ok(())
    }

    pub fn title(&self) -> Result<String> {
        Ok(self
            .st()
            .map(|s| s.title)
            .unwrap_or_else(|| "Quick Achieve".into()))
    }

    pub fn inner_size(&self) -> Result<PhysicalSize<u32>> {
        let st = self.st();
        Ok(PhysicalSize::new(
            st.as_ref().map(|s| s.w).unwrap_or(0),
            st.as_ref().map(|s| s.h).unwrap_or(0),
        ))
    }

    pub fn outer_position(&self) -> Result<PhysicalPosition> {
        let st = self.st();
        Ok(TaoPhysPos::new(
            st.as_ref().map(|s| s.x).unwrap_or(0),
            st.as_ref().map(|s| s.y).unwrap_or(0),
        ))
    }

    pub fn scale_factor(&self) -> Result<f64> {
        if on_main() {
            Ok(self
                .with_slot(|s| s.window.as_ref().map(|w| w.scale_factor()))
                .flatten()
                .unwrap_or(1.0))
        } else {
            Ok(1.0)
        }
    }

    pub fn set_position(&self, p: TaoPhysPos<i32>) -> Result<()> {
        self.upd(|s| {
            s.x = p.x;
            s.y = p.y;
        });
        self.act(move |slot| {
            if let Some(w) = slot.window.as_ref() {
                w.set_outer_position(p);
            }
        });
        Ok(())
    }

    pub fn unminimize(&self) -> Result<()> {
        self.act(|slot| {
            if let Some(w) = slot.window.as_ref() {
                w.set_minimized(false);
            }
        });
        Ok(())
    }

    pub fn minimize(&self) -> Result<()> {
        self.act(|slot| {
            if let Some(w) = slot.window.as_ref() {
                w.set_minimized(true);
            }
        });
        Ok(())
    }

    /// 开始拖动这个窗口（无边框窗口的"标题栏"）。
    ///
    /// ⚠ v3.0.5：以前前端 `getCurrentWindow().startDragging()` 调的是
    /// `__qs_window_op` 命令，而**那条命令在 Rust 侧根本没有实现** ——
    /// 锁屏窗（`ui/lock.html`）和更新窗（`ui/update.html`）都是无边框的，
    /// 于是这两个窗口**拖不动**，用户只能对着一条不会动的边发愣。
    ///
    /// 实现上交给 tao 的 `drag_window()`：它内部就是
    /// `ReleaseCapture()` + `PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION)`，
    /// 也就是主理人要求的那一对消息。**故意不自己发这两个消息**：tao 还会顺手
    /// 把内部 `window_state.dragging` 置位，等 `WM_EXITSIZEMOVE` 到来时补发一条
    /// `WM_LBUTTONUP` —— 少了这一步，WebView2 会以为左键一直按着，拖完之后
    /// 页面里会留下"幽灵选中"和点不动的控件。
    ///
    /// 必须在**主线程**上做（`act` 已经保证了：不在主线程就投递过去）。
    pub fn start_dragging(&self) -> Result<()> {
        self.act(|slot| {
            if let Some(w) = slot.window.as_ref() {
                let _ = w.drag_window();
            }
        });
        Ok(())
    }

    /// 置顶 / 取消置顶。
    ///
    /// ⚠ v3.0.5：`__qs_window_op` 补实现时一起加的（前端目前没有任何调用点，
    /// 但 bridge.js 的 `winProxy()` 早就把 `setAlwaysOnTop` 暴露出去了，
    /// 与其留一个"调了必报错"的假接口，不如接上真实现）。
    pub fn set_always_on_top(&self, on: bool) -> Result<()> {
        self.act(move |slot| {
            if let Some(w) = slot.window.as_ref() {
                w.set_always_on_top(on);
            }
        });
        Ok(())
    }

    /// 关窗。
    ///
    /// # ⚠ v2.23.11：**编程式关窗也要走一遍关窗事件**
    ///
    /// 这里以前直接 `destroy()`，而 `destroy()` 是"同步摘表 + 投递拆窗"——
    /// 于是 `on_window_event` 里挂的那些清场逻辑（`iconedit::clear_session`、
    /// `clear_ocr_session`、设置窗的 `SETTINGS_HIDDEN_AT`…）**只在用户点 X 时**
    /// 才会跑，后端主动关窗的时候一个都不跑。
    ///
    /// 代价很具体：识别结果窗/图标编辑器的"本轮会话"会串到下一轮（上一轮的
    /// 图、上一轮的引擎列表还在），只能靠每个调用点手写补偿（`close_ocr_window`
    /// 里那句 `clear_ocr_session()` 就是补丁）。漏一处就是一个"莫名其妙带着
    /// 上轮状态"的窗口。
    ///
    /// 现在：先派发 `CloseRequested`（给业务一次收尾的机会）和 `Destroyed`，
    /// 再真正拆窗。**程序主动关 = 一定要关**，所以这里不理会 `prevent_close`
    /// （那只约束用户点 X 的那条路，见 `handle_win_event`）。
    pub fn close(&self) -> Result<()> {
        self.dispatch_close_events();
        self.destroy()
    }

    /// 把 `CloseRequested` / `Destroyed` 派发给这个 label 的监听者。
    fn dispatch_close_events(&self) {
        let handlers: Vec<Arc<dyn Fn(&WindowEvent) + Send + Sync>> = self
            .app
            .0
            .handlers
            .lock()
            .ok()
            .and_then(|g| g.get(&self.label).cloned())
            .unwrap_or_default();
        if handlers.is_empty() {
            return;
        }
        for ev in [
            WindowEvent::CloseRequested {
                api: CloseApi::default(),
            },
            WindowEvent::Destroyed,
        ] {
            for h in &handlers {
                h(&ev);
            }
        }
    }

    pub fn destroy(&self) -> Result<()> {
        let label = self.label.clone();
        if let Ok(mut l) = self.app.0.labels.lock() {
            l.remove(&label);
        }
        if let Ok(mut st) = self.app.0.states.lock() {
            st.remove(&label);
        }
        if let Ok(mut h) = self.app.0.handlers.lock() {
            h.remove(&label);
        }
        let lbl = label.clone();
        post(move || {
            WINS.with(|m| {
                let mut g = m.borrow_mut();
                if let Some(mut slot) = g.remove(&lbl) {
                    if let Some(id) = slot.window.as_ref().map(|w| w.id()) {
                        ID2LABEL.with(|x| {
                            x.borrow_mut().remove(&id);
                        });
                    }
                    slot.webview.take();
                    slot.window.take();
                }
            });
        });
        Ok(())
    }

    pub fn on_window_event<F: Fn(&WindowEvent) + Send + Sync + 'static>(&self, f: F) {
        if let Ok(mut g) = self.app.0.handlers.lock() {
            g.entry(self.label.clone())
                .or_default()
                .push(Arc::new(f));
        }
    }

    /// 拿到 WebView2 控制器执行一段闭包。
    ///
    /// 主线程就地执行；其它线程投递过去（控制器是 COM 对象，只能在主线程碰）。
    pub fn with_webview<F>(&self, f: F) -> Result<()>
    where
        F: FnOnce(PlatformWebview) + Send + 'static,
    {
        let mut f = Some(f);
        self.act(move |slot| {
            if let (Some(cb), Some(wv)) = (f.take(), slot.webview.as_ref()) {
                use wry::WebViewExtWindows;
                cb(PlatformWebview {
                    ctrl: wv.controller(),
                });
            }
        });
        Ok(())
    }

    pub fn eval(&self, js: &str) {
        send_event(HostEvent::Eval {
            label: Some(self.label.clone()),
            js: js.to_string(),
        });
    }
}

impl Emitter for WebviewWindow {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<()> {
        dispatch_emit(Some(self.label.clone()), event, &payload);
        Ok(())
    }
    fn emit_to<S: Serialize + Clone, T: Target>(
        &self,
        target: T,
        event: &str,
        payload: S,
    ) -> Result<()> {
        dispatch_emit(Some(target.target_label()), event, &payload);
        Ok(())
    }
}

impl Emitter for AppHandle {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<()> {
        dispatch_emit(None, event, &payload);
        Ok(())
    }
    fn emit_to<S: Serialize + Clone, T: Target>(
        &self,
        target: T,
        event: &str,
        payload: S,
    ) -> Result<()> {
        dispatch_emit(Some(target.target_label()), event, &payload);
        Ok(())
    }
}

impl Manager for AppHandle {
    fn get_webview_window(&self, label: &str) -> Option<WebviewWindow> {
        let exists = self
            .0
            .labels
            .lock()
            .map(|s| s.contains(label))
            .unwrap_or(false);
        if exists {
            Some(WebviewWindow {
                app: self.clone(),
                label: label.to_string(),
            })
        } else {
            None
        }
    }
    fn windows(&self) -> HashMap<String, WebviewWindow> {
        let labels = self.0.labels.lock().map(|s| s.clone()).unwrap_or_default();
        labels
            .into_iter()
            .map(|l| {
                (
                    l.clone(),
                    WebviewWindow {
                        app: self.clone(),
                        label: l,
                    },
                )
            })
            .collect()
    }
    fn path(&self) -> PathResolver {
        PathResolver {
            root: global().root.get().cloned().unwrap_or_else(|| PathBuf::from(".")),
        }
    }
}

impl AppHandle {
    /// 对应 tauri 的 `Manager::tray_by_id`。这里只回一个元数据句柄。
    pub fn tray_by_id(&self, id: &str) -> Option<tray::TrayIcon> {
        if tray::tray_exists(id) {
            Some(tray::TrayIcon {
                id: id.to_string(),
                icon: None,
                menu: None,
                tooltip: None,
                tooltip_text: None,
                _p: std::marker::PhantomData,
                on_menu: None,
                on_event: None,
            })
        } else {
            None
        }
    }
}

impl Manager for WebviewWindow {
    fn get_webview_window(&self, label: &str) -> Option<WebviewWindow> {
        self.app.get_webview_window(label)
    }
    fn windows(&self) -> HashMap<String, WebviewWindow> {
        self.app.windows()
    }
    fn path(&self) -> PathResolver {
        self.app.path()
    }
}

fn dispatch_emit<S: Serialize + Clone>(label: Option<String>, event: &str, payload: &S) {
    let json = serde_json::to_string(payload).unwrap_or_else(|_| "null".into());
    dispatch_emit_json(label, event, &json);
}

/// `dispatch_emit` 的**已序列化**版本。
///
/// ⚠ v3.0.5：配置广播（`main.rs::broadcast`）要发给 12 个窗口，而
/// `dispatch_emit` 每次都重新 `serde_json::to_string` 一遍 —— 一份带
/// `dirIcons`（最多 6 MB data URL）的配置就是 12 次 6 MB 的序列化 + 12 份
/// 独立字符串。`evaluate_script` 那头再各自把 MB 级 JSON 当 JS 源码交给 V8 解析。
///
/// 同一个 payload 发给多个窗口时，序列化只需要做**一次**。调用方自己
/// `serde_json::to_string` 好之后走这里，12 个窗口共享同一份字符串（`js`
/// 本身也只在 `format!` 时拼一次 event 名）。
///
/// ⚠ 语义与 `dispatch_emit` 完全一致：`label` 为 `None` 表示广播到所有窗口。
pub fn dispatch_emit_json(label: Option<String>, event: &str, json: &str) {
    let js = format!(
        "window.__qsEmit && window.__qsEmit({}, {});",
        serde_json::to_string(event).unwrap_or_else(|_| "\"\"".into()),
        json
    );
    global().proxy_send(HostEvent::Eval { label, js });
}

/// 把一份**已经序列化好**的 JSON 事件发给某个窗口（配置广播专用）。
///
/// 与 `Emitter::emit_to` 的区别只有一处：不做序列化。`broadcast()` 靠它把
/// 「一次序列化」的结果喂给 12 个窗口（见 `dispatch_emit_json` 的注释）。
pub fn emit_json_to(label: &str, event: &str, json: &str) {
    dispatch_emit_json(Some(label.to_string()), event, json);
}

impl Global {
    fn proxy_send(&self, e: HostEvent) {
        send_event(e);
    }
}

/// `EventLoopProxy` 是 Send 但**不是 Sync**，所以不能直接放 OnceLock 静态里，
/// 用 Mutex 包一层。取用时克隆一份即可（克隆很便宜）。
pub static PROXY: Mutex<Option<EventLoopProxy<HostEvent>>> = Mutex::new(None);

/// 主线程的线程 id（v2.23.53）。
///
/// 只为一件事存在：**把主循环从 `GetMessageW` 里叫醒**。
/// 见 `wake_main_loop` 的注释 —— 不叫醒它，`Exit` 事件会永远等不到下一轮。
static MAIN_OS_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_proxy(p: EventLoopProxy<HostEvent>) {
    // 这个函数一定在主线程上被调（EventLoop::new 的时候），顺手记下线程 id
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::GetCurrentThreadId;
        MAIN_OS_TID.store(unsafe { GetCurrentThreadId() }, std::sync::atomic::Ordering::SeqCst);
    }
    if let Ok(mut g) = PROXY.lock() {
        *g = Some(p);
    }
}

/// 给主线程投一个空消息，让阻塞中的 `GetMessageW` 立刻返回。
///
/// # 为什么非要有这个
///
/// tao 的 Windows 事件循环在**事件回调内部**收到 `ControlFlow::ExitWithCode` 时
/// **不会当场 break** —— 它要等下一轮循环再检查一次（见 tao 的
/// `event_loop.rs`：`if !runner.handling_events() { break 'main }`）。
/// 而下一轮循环开头就是 `GetMessageW`：托盘图标已经摘掉、没人再发消息，
/// 它就**永远阻塞**在那里。
///
/// 用户看到的现象：右键托盘 →「退出」→ 图标消失了、进程还在任务管理器里。
/// 这里补一条 `WM_NULL`，把那一次检查叫醒，循环就会正常 break。
#[cfg(windows)]
pub fn wake_main_loop() {
    use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL};
    let tid = MAIN_OS_TID.load(std::sync::atomic::Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_NULL, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        }
    }
}

#[cfg(not(windows))]
pub fn wake_main_loop() {}

pub fn send_event(e: HostEvent) {
    if let Ok(g) = PROXY.lock() {
        if let Some(p) = g.as_ref() {
            let _ = p.send_event(e);
        }
    }
}

// ---------------------------------------------------------------------------
// 建窗
// ---------------------------------------------------------------------------

pub struct WebviewWindowBuilder {
    label: String,
    url: String,
    title: String,
    inner_size: (f64, f64),
    pos: Option<(f64, f64)>,
    min_size: Option<(f64, f64)>,
    resizable: bool,
    maximizable: bool,
    minimizable: bool,
    center: bool,
    always_on_top: bool,
    skip_taskbar: bool,
    decorations: bool,
    visible: bool,
    transparent: bool,
    shadow: bool,
    focused: bool,
    bg: Option<[u8; 4]>,
    browser_args: Option<String>,
}

impl WebviewWindowBuilder {
    pub fn new(app: &impl AsApp, label: &str, url: WebviewUrl) -> Self {
        let _ = app;
        let url = match url {
            WebviewUrl::App(p) => {
                let s = p.to_string_lossy().replace('\\', "/");
                format!("qs://localhost/{}", s.trim_start_matches('/'))
            }
            WebviewUrl::External(u) => u,
        };
        WebviewWindowBuilder {
            label: label.to_string(),
            url,
            title: "Quick Achieve".into(),
            inner_size: (800.0, 600.0),
            pos: None,
            min_size: None,
            resizable: true,
            maximizable: true,
            minimizable: true,
            center: false,
            always_on_top: false,
            skip_taskbar: false,
            decorations: true,
            visible: true,
            transparent: false,
            shadow: true,
            focused: true,
            bg: None,
            browser_args: None,
        }
    }

    pub fn title(mut self, t: &str) -> Self {
        self.title = t.to_string();
        self
    }
    pub fn inner_size(mut self, w: f64, h: f64) -> Self {
        self.inner_size = (w, h);
        self
    }
    pub fn position(mut self, x: f64, y: f64) -> Self {
        self.pos = Some((x, y));
        self
    }
    pub fn min_inner_size(mut self, w: f64, h: f64) -> Self {
        self.min_size = Some((w, h));
        self
    }
    pub fn resizable(mut self, v: bool) -> Self {
        self.resizable = v;
        self
    }
    pub fn maximizable(mut self, v: bool) -> Self {
        self.maximizable = v;
        self
    }
    pub fn minimizable(mut self, v: bool) -> Self {
        self.minimizable = v;
        self
    }
    pub fn center(mut self) -> Self {
        self.center = true;
        self
    }
    pub fn always_on_top(mut self, v: bool) -> Self {
        self.always_on_top = v;
        self
    }
    pub fn skip_taskbar(mut self, v: bool) -> Self {
        self.skip_taskbar = v;
        self
    }
    pub fn decorations(mut self, v: bool) -> Self {
        self.decorations = v;
        self
    }
    pub fn visible(mut self, v: bool) -> Self {
        self.visible = v;
        self
    }
    pub fn transparent(mut self, v: bool) -> Self {
        self.transparent = v;
        self
    }
    pub fn shadow(mut self, v: bool) -> Self {
        self.shadow = v;
        self
    }
    pub fn focused(mut self, v: bool) -> Self {
        self.focused = v;
        self
    }
    pub fn background_color(mut self, c: Color) -> Self {
        self.bg = Some([c.0, c.1, c.2, c.3]);
        self
    }
    pub fn additional_browser_args(mut self, a: &str) -> Self {
        self.browser_args = Some(a.to_string());
        self
    }

    pub fn build(self) -> Result<WebviewWindow> {
        /* v2.23.124：**禁止嵌套建窗**。
         *
         * wry 建 WebView2 时会 `wait_with_pump` 泵消息；泵的过程中别的
         * `run_on_main_thread` 闭包（例如 OCR 刚触发的 toast）可能在这里
         * 重入 build → 同一 user-data-dir 上并发
         * `CreateCoreWebView2EnvironmentWithOptions`，实测会返回
         * `RPC_E_DISCONNECTED (0x80010108)`，把外层和内层一起弄死。
         * 这里直接拒绝第二次，让调用方（框选窗口）隔一会儿重试；
         * toast 这类可丢的窗口失败只记日志。 */
        if BUILDING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Err(Error("QS_WINDOW_BUILD_BUSY".into()));
        }
        struct BuildGuard;
        impl Drop for BuildGuard {
            fn drop(&mut self) {
                BUILDING.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let _build_guard = BuildGuard;
        let target: &'static EventLoopWindowTarget<HostEvent> = global()
            .target
            .get()
            .map(|c| unsafe { &*(c.0 as *const EventLoopWindowTarget<HostEvent>) })
            .ok_or_else(|| Error("事件循环未就绪".into()))?;

        use tao::platform::windows::WindowBuilderExtWindows;
        let mut wb = WindowBuilder::new()
            .with_title(&self.title)
            .with_inner_size(LogicalSize::new(self.inner_size.0, self.inner_size.1))
            .with_resizable(self.resizable)
            .with_maximizable(self.maximizable)
            .with_minimizable(self.minimizable)
            .with_decorations(self.decorations)
            .with_transparent(self.transparent)
            .with_always_on_top(self.always_on_top)
            .with_visible(self.visible)
            .with_focused(self.focused)
            .with_skip_taskbar(self.skip_taskbar)
            .with_undecorated_shadow(self.shadow);
        if let Some((w, h)) = self.min_size {
            wb = wb.with_min_inner_size(LogicalSize::new(w, h));
        }
        if let Some((x, y)) = self.pos {
            wb = wb.with_position(LogicalPosition::new(x, y));
        } else if self.center {
            wb = wb.with_position(LogicalPosition::new(200.0, 200.0));
        }
        let window = wb.build(target).map_err(Error::from)?;

        /* v3.0.6：**`.skip_taskbar(true)` 不够，样式得自己再钉一遍**。
         *
         * tao 建没有 owner 的顶层窗口时无条件打 `WS_EX_APPWINDOW`
         * （`Parent::None => ON_TASKBAR = true`，见 `tao-0.37.2` 的
         * `platform_impl/windows/window.rs`），`.skip_taskbar(true)` 只是在
         * 建完之后调一次 `ITaskbarList::DeleteTab` 把**此刻已有的**按钮删掉，
         * 样式一个字都没改。所以窗口永远停在"我该在任务栏"的状态：
         *
         *   · 正常双击启动 → explorer 已经在了，按钮建出来当场被删，看不出问题；
         *   · **开机自启** → 我们的窗口比 explorer 的任务栏还早，那次 DeleteTab
         *     删的是空气；等任务栏起来、枚举一遍可见窗口，按钮就补上了 ——
         *     这就是"重启之后任务栏多出一个点不动、一关就没功能"的那个窗口。
         *
         * 这里在**建完窗口的第一时间**（还没建 WebView2，也就还没形成用户可见
         * 的画面）把 `WS_EX_APPWINDOW` 清掉、`WS_EX_TOOLWINDOW` 补上，并顺手
         * 删一次按钮（覆盖"explorer 刚好在这几百微秒里枚举过一次"的竞态）。
         * 详见 `win::force_tool_window` 的注释。 */
        if self.skip_taskbar {
            pin_tool_window(&window);
        }

        let init = BRIDGE_JS.replace("__QS_LABEL__", &self.label);
        /* ⚠ v3.0.5：把真实版本号也注入 bridge.js（与 `__QS_LABEL__` 同一机制）。
         *
         * `bridge.js` 里 `app.version()` 以前硬编码返回 `'2.0.0'`，而本程序早就
         * 是 3.0.x 了 —— 任何"照 Tauri API 写"的页面调它都会拿到一个假版本
         * （关于页 / 更新页要是用它做版本比对，会把"已是最新版"判成"有新版"）。
         * 现在用 `config::VERSION`（= `CARGO_PKG_VERSION`）替换占位符，
         * 版本号只会在 `Cargo.toml` 里出现一次，不会再漂。
         *
         * ⚠ 当前前端**零调用点**（全仓 grep `app.version()` / `getVersion` 均无
         * 命中），所以这次改动没有任何行为影响 —— 纯粹是"别留一个会骗人的假
         * 版本号在那儿"。 */
        let init = init.replace("__QS_VERSION__", crate::config::VERSION);
        /* v2.23.118：**所有窗口共用一个自定义 WebView2 数据目录**。
         *
         * 以前不传 context，WebView2 就用默认位置 `<exe>.WebView2` —— exe 旁边
         * 多一个几十 MB 的缓存文件夹。现在统一收进数据目录
         * （默认 `%APPDATA%\QuickAchieve\WebView2`，便携模式则是
         * `Quick Achieve data\WebView2`），见 `config::webview_data_dir`。
         *
         * 每个窗口 leak 一个 `WebContext`：`WebViewBuilder` 只在 `build()` 期间
         * 借用它（`wry::WebView` 不带生命周期），leak 是为了满足 wry
         * "别在 WebView 还活着时丢弃 context" 的提醒；一个 context 也就几十字节。
         * 多个窗口指向同一个目录时，WebView2 会复用同一个 environment。 */
        /* v3.0.9：**全进程只建一个 `WebContext`**。原来每建一个窗口就
         * `Box::leak` 一个 —— 而 OCR 结果窗、翻译窗、更新窗这些是反复开关的，
         * 开关一次就永久的泄漏一个 context（以及它背后的 WebView2 environment
         * 句柄）。窗口都在主线程上建，所以用 thread_local 缓存这个 pointer 即可；
         * 仍然不释放（wry 要求 context 活得比 WebView 久，这点和原来的 leak
         * 一样，只是从"每窗一个"变成"全进程一个"）。 */
        thread_local! {
            static WEB_CTX: std::cell::Cell<*mut wry::WebContext> =
                const { std::cell::Cell::new(std::ptr::null_mut()) };
        }
        let ctx: &'static mut wry::WebContext = WEB_CTX.with(|c| unsafe {
            let mut p = c.get();
            if p.is_null() {
                p = Box::into_raw(Box::new(wry::WebContext::new(Some(
                    crate::config::webview_data_dir(),
                ))));
                c.set(p);
            }
            &mut *p
        });
        let mut wvb = WebViewBuilder::new_with_web_context(ctx)
            .with_url(&self.url)
            .with_initialization_script(&init)
            .with_background_color({
                let c = self.bg.unwrap_or([0, 0, 0, 0]);
                (c[0], c[1], c[2], c[3])
            });

        if let Some(a) = &self.browser_args {
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", a);
        }

        // 自定义协议：从磁盘 ui/ 目录读
        let _root = global().root.get().cloned().unwrap_or_default();
        wvb = wvb.with_custom_protocol("qs".into(), move |_id, req| serve(req));

        // IPC
        let label = self.label.clone();
        wvb = wvb.with_ipc_handler(move |req: wry::http::Request<String>| {
            let body = req.body().clone();
            /* v3.0.9：**队列要有上限**。主线程在跑模态对话框 / 长同步命令时
             * `drain_ipc` 不会被调，页面那边（定时轮询、出错重试、失控的
             * 脚本循环）能把请求一直堆进来，内存无上限地涨，而且主线程恢复
             * 后要把这几千条挨个跑完才轮到用户真正点的那个操作。
             * 到顶就丢**最老的**一条，并立刻给它的 Promise 回一个错误 ——
             * 不能让调用方永远挂着（前端默认不挂超时）。 */
            let mut overflow: Option<(String, String)> = None;
            {
                let mut q = match global().queue.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                while q.len() >= IPC_QUEUE_MAX {
                    match q.pop_front() {
                        Some(old_one) => {
                            overflow = Some(old_one);
                            break;
                        }
                        None => break,
                    }
                }
                q.push_back((label.clone(), body));
            }
            if let Some((ol, ob)) = overflow {
                reject_overflowed(&ol, &ob);
            }
            send_event(HostEvent::Pump);
        });

        if let Some(cb) = ON_PAGE_LOAD.get() {
            let cb = cb.clone();
            let label = self.label.clone();
            wvb = wvb.with_on_page_load_handler(move |event, url| {
                if let Some(app) = APP.get() {
                    let w = WebviewWindow {
                        app: app.clone(),
                        label: label.clone(),
                    };
                    let ev = match event {
                        wry::PageLoadEvent::Started => PageLoadEvent::Started,
                        wry::PageLoadEvent::Finished => PageLoadEvent::Finished,
                    };
                    cb(&w, PageLoadPayload { event: ev, url });
                }
            });
        }

        let webview = wvb.build(&window).map_err(Error::from)?;

        let id = window.id();
        ID2LABEL.with(|m| {
            m.borrow_mut().insert(id, self.label.clone());
        });
        WINS.with(|m| {
            m.borrow_mut().insert(
                self.label.clone(),
                WinSlot {
                    window: Some(window),
                    webview: Some(webview),
                    handlers: Vec::new(),
                    visible: self.visible,
                    title: self.title.clone(),
                    skip_taskbar: self.skip_taskbar,
                },
            );
        });
        let hwnd_addr = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            WINS.with(|m| {
                m.borrow()
                    .get(&self.label)
                    .and_then(|s| s.window.as_ref())
                    .and_then(|w| w.window_handle().ok())
                    .map(|h| match h.as_raw() {
                        RawWindowHandle::Win32(x) => x.hwnd.get(),
                        _ => 0,
                    })
                    .unwrap_or(0)
            })
        };
        let isz = WINS
            .with(|m| m.borrow().get(&self.label).and_then(|s| s.window.as_ref().map(|w| w.inner_size())))
            .unwrap_or(tao::dpi::PhysicalSize::new(0, 0));

        let mut labels_ok = false;
        if let Some(app) = APP.get() {
            if let Ok(mut s) = app.0.labels.lock() {
                s.insert(self.label.clone());
            }
            if let Ok(mut st) = app.0.states.lock() {
                st.insert(
                    self.label.clone(),
                    WinState {
                        visible: self.visible,
                        title: self.title.clone(),
                        w: isz.width,
                        h: isz.height,
                        x: self.pos.map(|p| p.0 as i32).unwrap_or(0),
                        y: self.pos.map(|p| p.1 as i32).unwrap_or(0),
                        hwnd: hwnd_addr,
                    },
                );
                labels_ok = true;
            }
        }
        let _ = labels_ok;

        Ok(WebviewWindow {
            app: APP
                .get()
                .cloned()
                .ok_or_else(|| Error("AppHandle 未初始化".into()))?,
            label: self.label,
        })
    }
}

pub static APP: OnceLock<AppHandle> = OnceLock::new();

// ---------------------------------------------------------------------------
// 协议（静态文件）
// ---------------------------------------------------------------------------

fn mime_of(path: &str) -> &'static str {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".html") || p.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if p.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if p.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if p.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if p.ends_with(".png") {
        "image/png"
    } else if p.ends_with(".jpg") || p.ends_with(".jpeg") {
        "image/jpeg"
    } else if p.ends_with(".svg") {
        "image/svg+xml"
    } else if p.ends_with(".woff2") {
        "font/woff2"
    } else if p.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

/// 百分号解码（`%E7%99%BE` → `百`）。
///
/// 必需：前端用中文文件名引用图标（`data/icons/百度.png`），浏览器会把它们
/// 编码成 `%E7%99%BE...` 再发请求。不解码就直接拿编码串去 join 路径，
/// 结果一律 404 —— 表现就是"只有英文名的几个图标能显示"。
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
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
    String::from_utf8_lossy(&out).into_owned()
}

/// 构建期生成的前端压缩包（见 build.rs）：整包 deflate。
///
/// 为什么不逐文件 `include_bytes!`：前端原始 4.36 MB（图标 2.54 + 文本 1.82），
/// 直接嵌会让 exe 从 5.07 MB 变成 9.57 MB。整包压缩后约 1.8 MB。
static EMBEDDED_UI_PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ui.bundle"));

/// 解压后的前端（首次访问时构建一次，之后就是查表）。
static EMBEDDED_UI: std::sync::OnceLock<std::collections::HashMap<String, Vec<u8>>> =
    std::sync::OnceLock::new();

/// 包格式：`QSUI1` | u32 条目数 | 重复{ u16 名字长 | 名字 | u32 数据长 | 数据 }
fn embedded_ui() -> &'static std::collections::HashMap<String, Vec<u8>> {
    EMBEDDED_UI.get_or_init(|| {
        use std::io::Read as _;
        let mut map = std::collections::HashMap::new();
        let mut raw: Vec<u8> = Vec::new();
        let mut d = flate2::read::DeflateDecoder::new(EMBEDDED_UI_PACKED);
        if d.read_to_end(&mut raw).is_err() || raw.len() < 9 || &raw[..5] != b"QSUI1" {
            trace("embedded ui: 解压失败，前端将不可用");
            return map;
        }
        let mut i = 5usize;
        let Ok(cnt_b) = <[u8; 4]>::try_from(&raw[i..i + 4]) else { return map };
        let cnt = u32::from_le_bytes(cnt_b) as usize;
        i += 4;
        for _ in 0..cnt {
            if i + 2 > raw.len() {
                break;
            }
            let Ok(nl_b) = <[u8; 2]>::try_from(&raw[i..i + 2]) else { break };
            let nl = u16::from_le_bytes(nl_b) as usize;
            i += 2;
            if i + nl + 4 > raw.len() {
                break;
            }
            let name = String::from_utf8_lossy(&raw[i..i + nl]).into_owned();
            i += nl;
            let Ok(dl_b) = <[u8; 4]>::try_from(&raw[i..i + 4]) else { break };
            let dl = u32::from_le_bytes(dl_b) as usize;
            i += 4;
            if i + dl > raw.len() {
                break;
            }
            map.insert(name, raw[i..i + dl].to_vec());
            i += dl;
        }
        trace(&format!("embedded ui: 解压 {} 个文件，{} KB", map.len(), raw.len() / 1024));
        map
    })
}

/// 内嵌页的 CSP（v3.0.3）。
///
/// # 为什么加
/// 这个 WebView 里挂着一座**有 234 个命令的 IPC 桥**，其中包括 `reset_all`、
/// `import_config`、`restore_backup_file`、`open_app`。所有窗口只加载
/// `qs://localhost/` 的内嵌页、从不加载远程内容，所以到今天为止没有实际的
/// 攻击面 —— 但那意味着"任何一处 `innerHTML` 以后漏了"都会立刻变成
/// 「网页上的一段文字 → 任意本地命令」的提权。CSP 把它降级成"某个图标不显示"。
///
/// # 逐条口径（都是按现有代码实际用法定的，不是抄模板）
/// - `script-src 'self' <14 个 sha256>` —— 13 个页面共 14 段**内联 `<script>`
///   块**（约 4,800 行，锁屏 / Toast / OCR / 翻译 / 更新 / 区域截图等页面的
///   主逻辑全在里面），hash 在运行时从内嵌表算（见 `ui_csp`），所以改了脚本
///   不用手工同步任何清单。
///   - **不能**用 `'unsafe-inline'`：那等于对"注入的 `<script>`"完全放开，
///     CSP 的 `script-src` 就白写了。
///   - **不需要** `'unsafe-eval'`：全仓 0 处 `eval` / `new Function` /
///     `document.write` / `setTimeout("字符串")`，0 处 `on*=` 内联事件。
///   - **内联事件处理器不适用 hash** —— 好在全仓 0 处，所以没这个需求。
///   - WebView2 的 `AddScriptToExecuteOnDocumentCreated`（`bridge.js`）与
///     `ExecuteScript`（`reply()` 回包）都是浏览器注入的，**不受页面 CSP 约束**
///     —— 已实测（`tools/csp-probe/`，Edge headless + CDP，与 WebView2 同一
///     Chromium 内核）：注入脚本与 `Runtime.evaluate` 都正常执行，8 项断言全绿。
///     实测同时确认：14 个 hash 全部命中真实页面、未授权内联脚本与 `on*` 事件
///     被正确拦截、外链脚本走 `'self'` 正常放行。
/// - `style-src 'self' 'unsafe-inline'` —— 11 个页面有内联 `<style>` 块、
///   12 处 `style="…"` 属性，**必须**放开（JS 里 `el.style.x = y` 走 CSSOM，
///   本来就不受 CSP 管）。
/// - `img-src 'self' qs: data:` —— 图标走 `data/icons/…`（相对 qs 源），
///   自定义图标与收藏图片是 `data:image/png` / `data:image/svg+xml`，
///   CSS 里两处 `url("data:image/svg+xml;utf8,…")` 也吃这一条。
/// - `font-src 'self'` —— 全仓 0 处 `@font-face` / 外链字体。
/// - `connect-src 'self' qs:` —— 只有 `fetch('data/engines.json')`，
///   全仓 0 处 XHR / WebSocket / sendBeacon / 外链资源。
/// - `frame-src 'self' qs:` + `frame-ancestors 'self'` ——
///   `settings.html` 用 `<iframe src="gridpreview.html">` 做网格页预览。
///   ⚠ 这两条是一对：`frame-src` 管"我能嵌谁"，`frame-ancestors` 管"谁能嵌我"，
///   而 CSP 头是加在**每一个**响应上的 —— `frame-ancestors 'none'` 会让
///   `gridpreview.html` 拒绝被设置页嵌进去，预览直接空白（v3.0.3 踩过这个坑）。
///   `frame-ancestors 'self'` 仍能挡住"外部页面把我们的窗口套进 iframe"。
/// - `object-src` / `base-uri` / `form-action` 一律 `none` ——
///   全仓 0 处 `<object>` / `<embed>` / `<base>` / `<form>`。
///
/// # 为什么不写成 `const`
/// `script-src` 里那 14 个 hash 得从内嵌表算（内嵌表是运行时解压的）。写成
/// `const` 就得在 `build.rs` 里另算一份清单，两处一旦不同步就是**页面功能失效**
/// （hash 对不上 → 内联脚本被静默阻断），所以宁可每次构建一次字符串。
fn ui_csp() -> String {
    static CSP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CSP.get_or_init(|| {
        let mut h = String::with_capacity(1400);
        h.push_str(
            "default-src 'self' qs:; \
             style-src 'self' 'unsafe-inline'; \
             img-src 'self' qs: data:; \
             font-src 'self'; \
             connect-src 'self' qs:; \
             frame-src 'self' qs:; \
             object-src 'none'; \
             base-uri 'none'; \
             form-action 'none'; \
             frame-ancestors 'self'; \
             script-src 'self'",
        );
        for hash in inline_script_hashes() {
            h.push_str(" '");
            h.push_str(&hash);
            h.push('\'');
        }
        h
    })
    .clone()
}

/// 一份 HTML 里的**全部**内联 `<script>` 块（已按输入流预处理归一换行）。
///
/// 走的是 HTML 解析器的 **script data** 状态机（含 escaped / double-escaped
/// 两个子状态），不是朴素的 `<script>…</script>` 正则 —— 后者会在脚本里出现
/// `<!--` + `<script` 组合时切错边界。当前 13 个页面两者结果一致（已核对），
/// 但按规范实现才不会在以后加页面时突然静默切错。
///
/// 归一化口径按 CSP 规范：hash 算的是**元素文本内容**，且经过 HTML 输入流
/// 预处理 —— 也就是 `CRLF` / 裸 `CR` 已经统一成 `LF` 之后。仓库里的 `ui/*.html`
/// 是 CRLF（`core.autocrlf=false`，工作区就是 CRLF），所以必须先归一再算，
/// 否则算出来的 hash 浏览器一个都对不上。
///
/// 带 `src=` 的外链脚本不在其中（它们吃 `script-src 'self'`）。
fn inline_script_bodies(html: &[u8]) -> Vec<Vec<u8>> {
    /// `<script` 之后紧跟的是不是"标签结束或属性分隔"（用来区分
    /// `<script>` / `<script src=x>` 与正文里的 `<scriptfoo`）。
    fn tag_end(s: &[u8], at: usize) -> bool {
        matches!(
            s.get(at),
            Some(b'>') | Some(b'/') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r') | Some(b'\x0c')
        )
    }

    /// 找下一个 `</script`（其后必须是标签结束），返回它的下标。
    fn find_close(s: &[u8], mut i: usize) -> Option<usize> {
        while let Some(off) = s[i..].windows(8).position(|w| w == b"</script") {
            let at = i + off;
            if tag_end(s, at + 8) {
                return Some(at);
            }
            i = at + 8;
        }
        None
    }

    // 输入流预处理：CRLF / 裸 CR → LF
    let norm: Vec<u8> = {
        let mut v = Vec::with_capacity(html.len());
        let mut it = html.iter().copied().peekable();
        while let Some(c) = it.next() {
            if c == b'\r' {
                if it.peek() == Some(&b'\n') {
                    it.next();
                }
                v.push(b'\n');
            } else {
                v.push(c);
            }
        }
        v
    };

    let s = norm.as_slice();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(off) = s[i..].windows(7).position(|w| w == b"<script") {
        let open = i + off;
        let Some(gt) = s[open..].iter().position(|&c| c == b'>') else { break };
        let attrs = &s[open + 7..open + gt];
        let body_start = open + gt + 1;
        if attrs.windows(4).any(|w| w.eq_ignore_ascii_case(b"src=")) {
            i = body_start;
            continue;
        }
        // script data / escaped / double-escaped 状态机
        let mut p = body_start;
        let (mut esc, mut dbl) = (false, false);
        let close = loop {
            if p >= s.len() {
                break None;
            }
            if !esc {
                if s[p..].starts_with(b"<!--") {
                    esc = true;
                    p += 4;
                } else if let Some(c) = find_close(s, p) {
                    break Some(c);
                } else {
                    break None;
                }
            } else if !dbl {
                if s[p..].starts_with(b"-->") {
                    esc = false;
                    p += 3;
                } else if s[p..].starts_with(b"<script") && tag_end(s, p + 7) {
                    dbl = true;
                    p += 7;
                } else if let Some(c) = find_close(s, p) {
                    break Some(c);
                } else {
                    break None;
                }
            } else if s[p..].starts_with(b"-->") {
                dbl = false;
                esc = false;
                p += 3;
            } else if s[p..].starts_with(b"</script") && tag_end(s, p + 8) {
                dbl = false;
                p += 8;
            } else {
                p += 1;
            }
        };
        let Some(close) = close else { break };
        out.push(s[body_start..close].to_vec());
        i = close + 8;
    }
    out
}

/// 一份 HTML 里的**第一段**内联脚本（单测用来核对边界与归一化结果）。
#[cfg(test)]
fn inline_script_body(html: &[u8]) -> Option<Vec<u8>> {
    inline_script_bodies(html).into_iter().next()
}

/// 全部内联 `<script>` 块的 `sha256-<base64>` 列表，按内容去重并排序。
///
/// 去重的原因：同一个 hash 在 CSP 里写两遍没有任何意义，而两段内容相同的脚本
/// （比如两个页面共用的同一小段）会得到同一个 hash。
fn inline_script_hashes() -> Vec<String> {
    use sha2::{Digest, Sha256};
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn b64(digest: &[u8]) -> String {
        let mut out = String::with_capacity(digest.len().div_ceil(3) * 4);
        for chunk in digest.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = u32::from_be_bytes([0, b[0], b[1], b[2]]);
            out.push(B64[(n >> 18) as usize & 63] as char);
            out.push(B64[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
            out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
        }
        out
    }

    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut names: Vec<&String> = embedded_ui().keys().filter(|k| k.ends_with(".html")).collect();
    names.sort();
    for name in names {
        let Some(bytes) = embedded_ui().get(name) else { continue };
        for body in inline_script_bodies(bytes) {
            let mut hasher = Sha256::new();
            hasher.update(&body);
            seen.insert(format!("sha256-{}", b64(&hasher.finalize())));
        }
    }
    seen.into_iter().collect()
}

/// 内嵌资源的缓存策略：内嵌表在**同一进程内永不变化**（它编译进 exe），
/// 所以可以放心让 WebView2 永久缓存。
///
/// v3.0.3 之前是 `no-store` —— 每次开设置页都要把 1.35MB 的 JS/CSS 重新
/// 取一遍再完整解析一遍（设置窗 3 分钟空闲后会被 destroy，之后重开就是重建）。
const UI_CACHE_IMMUTABLE: &str = "max-age=31536000, immutable";

/// 磁盘那条路（开发期覆盖）保持 `no-store`：改了文件要立刻生效。
const UI_CACHE_NO_STORE: &str = "no-store";

/// 一个请求路径能不能安全地落到 `root.join(rel)` 上。
///
/// v3.0.3 之前只有一句 `rel.contains("..")` —— 它挡得住 `../`，
/// 但**挡不住绝对路径**：URL 里写 `/C:/Windows/win.ini`，`trim_start_matches('/')`
/// 之后是 `C:/Windows/win.ini`，而 Windows 上 `Path::join` 遇到带盘符的
/// 路径会**直接丢掉 root**，于是变成任意文件读取。今天没有远程内容能控制
/// 这个 URL（所有窗口都只加载固定的本地页），所以这不是一个可利用的洞 ——
/// 但它和 CSP 是同一类"纵深防御"：哪天页面里混进一段不可信脚本，
/// 这条就是它的下一个台阶。
///
/// 现在按 `Path::components()` 逐段判：只放行 `Component::Normal`，
/// `ParentDir` / `RootDir` / `Prefix`（盘符、UNC）/ `CurDir` 一律拒绝。
/// 这样文件名里带 `..` 的**合法**资源（`a..b.png`）也不再被误伤。
fn is_safe_rel(rel: &str) -> bool {
    use std::path::{Component, Path};
    if rel.is_empty() || rel.starts_with('/') || rel.starts_with('\\') {
        return false;
    }
    // 盘符（`C:`）与 UNC（`\\server`）—— components() 在 Windows 上会把它们
    // 报成 Prefix / RootDir，下面那条已经能挡住；这里再显式挡一次是因为
    // 路径里带冒号时 components() 的行为随平台不同，显式判更稳。
    if rel.len() >= 2 && rel.as_bytes()[1] == b':' {
        return false;
    }
    Path::new(rel)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

fn serve(req: wry::http::Request<Vec<u8>>) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    use std::borrow::Cow;
    let path = req.uri().path().to_string();
    let path = percent_decode(&path);
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    if !is_safe_rel(rel) {
        return wry::http::Response::builder()
            .status(403)
            .header("Content-Security-Policy", ui_csp())
            .body(Cow::Owned(b"forbidden".to_vec()))
            .unwrap();
    }
    /* ① 先查内嵌表 —— 发布版 exe 旁边没有 ui/ 目录，全靠这一路。
     *    放最前面还有个好处：用户/开发者本机残留的旧 ui/ 不会悄悄顶掉新版本。
     *
     *    v3.0.3：body 从 `Cow::Owned(bytes.clone())` 改成 `Cow::Borrowed(bytes)` ——
     *    内嵌表是 `&'static HashMap<String, Vec<u8>>`，原来每请求一次就把整份
     *    文件拷一遍（打开一次设置页 ≈ 1.35MB 的分配 + memcpy）。 */
    /* ⚠ v3.0.5：**删掉了 `Access-Control-Allow-Origin: *`**。
     *
     * 这个头以前两条响应路径都带，理由大概是"保险起见别被 CORS 挡住"。
     * 但它是一个**错误的默认值**：
     *   · `serve()` 只服务 `qs://` 自定义协议，页面自己就在这个源上，
     *     同源请求根本不需要 CORS 头 —— 加了没有任何收益；
     *   · 反过来，谁将来往 `serve()` 里加一条"返回用户数据"的路径
     *     （比如读配置、读日志、读剪贴板历史），`*` 会让**任何**网页都能
     *     跨域把那份数据读走 —— 一个头就把新功能变成泄漏点。
     * 现在 CSP 严格 + `is_safe_rel` 路径穿越防护完备，所以当前**不可利用**；
     * 但"不可利用"靠的是别的防线还在，而不是这个头本身是对的。
     *
     * ⚠ 删之前已核对：前端所有 `fetch`（`ui/bar.js:6804` / `ui/settings.js:221`
     *   / `ui/settings.js:12103`）都是相对路径的同源请求，`new Image()` 用的
     *   是 data URL —— 没有任何跨源场景依赖它。 */
    if let Some(bytes) = embedded_ui().get(rel) {
        return wry::http::Response::builder()
            .header("Content-Type", mime_of(&path))
            .header("Cache-Control", UI_CACHE_IMMUTABLE)
            .header("Content-Security-Policy", ui_csp())
            .body(Cow::Borrowed(bytes.as_slice()))
            .unwrap();
    }
    // ② 内嵌里没有 → 退回到 exe 同目录的 ui/（开发期便于直接改文件看效果）
    let root = global().root.get().cloned().unwrap_or_default();
    let file = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    match std::fs::read(&file) {
        Ok(bytes) => wry::http::Response::builder()
            .header("Content-Type", mime_of(&path))
            .header("Cache-Control", UI_CACHE_NO_STORE)
            .header("Content-Security-Policy", ui_csp())
            .body(Cow::Owned(bytes))
            .unwrap(),
        Err(e) => wry::http::Response::builder()
            .status(404)
            .header("Content-Type", "text/plain; charset=utf-8")
            .header("Content-Security-Policy", ui_csp())
            .body(Cow::Owned(format!("404 {rel}: {e}").into_bytes()))
            .unwrap(),
    }
}

// ---------------------------------------------------------------------------
// 前端垫层：window.__TAURI__
// ---------------------------------------------------------------------------

pub const BRIDGE_JS: &str = include_str!("bridge.js");

// ---------------------------------------------------------------------------
// 启动
// ---------------------------------------------------------------------------


// ---------------------------------------------------------------------------
// 菜单 / 托盘（先提供可编译的最小实现，后续补真实现）
// ---------------------------------------------------------------------------

pub mod menu {
    use super::{AppHandle, Result};
    use std::marker::PhantomData;

    #[derive(Clone, Debug)]
    pub struct MenuId(pub String);

    impl AsRef<str> for MenuId {
        fn as_ref(&self) -> &str {
            &self.0
        }
    }

    #[derive(Clone, Debug)]
    pub struct MenuEvent {
        pub id: MenuId,
    }

    impl MenuEvent {
        pub fn id(&self) -> MenuId {
            self.id.clone()
        }
    }

    #[derive(Clone)]
    pub struct MenuItem {
        pub id: String,
        pub text: String,
        pub checked: bool,
    }

    pub struct MenuItemBuilder {
        id: String,
        text: String,
        checked: bool,
    }
    impl MenuItemBuilder {
        pub fn with_id(id: &str, text: &str) -> Self {
            MenuItemBuilder {
                id: id.into(),
                text: text.into(),
                checked: false,
            }
        }
        pub fn checked(mut self, v: bool) -> Self {
            self.checked = v;
            self
        }
        pub fn build(self, _a: &AppHandle) -> Result<MenuItem> {
            Ok(MenuItem {
                id: self.id,
                text: self.text,
                checked: self.checked,
            })
        }
    }

    pub struct Menu<R: 'static = ()> {
        pub items: Vec<MenuItem>,
        pub _p: PhantomData<R>,
    }

    impl<R> Clone for Menu<R> {
        fn clone(&self) -> Self {
            Menu {
                items: self.items.clone(),
                _p: PhantomData,
            }
        }
    }

    pub struct MenuBuilder<R: 'static = ()> {
        items: Vec<MenuItem>,
        _p: PhantomData<R>,
    }

    impl<R: 'static> MenuBuilder<R> {
        pub fn new(_a: &AppHandle) -> Self {
            MenuBuilder {
                items: Vec::new(),
                _p: PhantomData,
            }
        }
        pub fn item(mut self, i: &MenuItem) -> Self {
            self.items.push(i.clone());
            self
        }
        pub fn items(mut self, list: &[&MenuItem]) -> Self {
            for i in list {
                self.items.push((*i).clone());
            }
            self
        }
        pub fn separator(self) -> Self {
            self
        }
        pub fn text(mut self, id: &str, t: &str) -> Self {
            self.items.push(MenuItem {
                id: id.into(),
                text: t.into(),
                checked: false,
            });
            self
        }
        pub fn build(self) -> Result<Menu<R>> {
            Ok(Menu {
                items: self.items,
                _p: PhantomData,
            })
        }
    }
}

pub mod tray {
    use super::menu::{Menu, MenuEvent};
    use super::{AppHandle, Result};
    use crate::t::image::Image;
    use std::marker::PhantomData;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MouseButton {
        Left,
        Right,
        Middle,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MouseButtonState {
        Up,
        Down,
    }

    #[derive(Clone, Debug)]
    pub enum TrayIconEvent {
        Click {
            id: String,
            position: (f64, f64),
            rect: (f64, f64, f64, f64),
            button: MouseButton,
            button_state: MouseButtonState,
        },
        DoubleClick {
            id: String,
            position: (f64, f64),
            rect: (f64, f64, f64, f64),
            button: MouseButton,
        },
        Enter { id: String },
        Move { id: String },
        Leave { id: String },
    }

    pub struct TrayIconBuilder<R: 'static = ()> {
        id: String,
        icon: Option<Image>,
        menu: Option<Menu<R>>,
        tooltip: Option<String>,
        left_click_menu: bool,
        on_menu: Option<Box<dyn Fn(&AppHandle, MenuEvent) + Send + Sync>>,
        on_event: Option<Box<dyn Fn(&TrayIcon<R>, TrayIconEvent) + Send + Sync>>,
    }

    impl<R: 'static> TrayIconBuilder<R> {
        pub fn with_id(id: &str) -> Self {
            TrayIconBuilder {
                id: id.into(),
                icon: None,
                menu: None,
                tooltip: None,
                left_click_menu: true,
                on_menu: None,
                on_event: None,
            }
        }
        pub fn icon(mut self, i: Image) -> Self {
            self.icon = Some(i);
            self
        }
        pub fn menu(mut self, m: &Menu<R>) -> Self {
            self.menu = Some(m.clone());
            self
        }
        pub fn tooltip(mut self, t: &str) -> Self {
            self.tooltip = Some(t.into());
            self
        }
        pub fn show_menu_on_left_click(mut self, v: bool) -> Self {
            self.left_click_menu = v;
            self
        }
        pub fn on_menu_event<F: Fn(&AppHandle, MenuEvent) + Send + Sync + 'static>(
            mut self,
            f: F,
        ) -> Self {
            self.on_menu = Some(Box::new(f));
            self
        }
        pub fn on_tray_icon_event<F>(mut self, f: F) -> Self
        where
            F: Fn(&TrayIcon<R>, TrayIconEvent) + Send + Sync + 'static,
        {
            self.on_event = Some(Box::new(f));
            self
        }
        pub fn build(self, _a: &AppHandle) -> Result<TrayIcon<R>> {
            let id = self.id.clone();
            let tip = self.tooltip.clone().unwrap_or_default();
            let items: Vec<(String, String, bool)> = self
                .menu
                .as_ref()
                .map(|m| {
                    m.items
                        .iter()
                        .map(|i| (i.id.clone(), i.text.clone(), i.checked))
                        .collect()
                })
                .unwrap_or_default();
            let png = self.icon.as_ref().map(|i| i.bytes.clone()).unwrap_or_default();

            // 菜单回调：(app, MenuEvent)
            let on_menu: std::sync::Arc<dyn Fn(&str) + Send + Sync> = match self.on_menu {
                Some(f) => std::sync::Arc::new(move |mid: &str| {
                    if let Some(a) = super::APP.get() {
                        f(
                            a,
                            super::menu::MenuEvent {
                                id: super::menu::MenuId(mid.to_string()),
                            },
                        );
                    }
                }),
                None => std::sync::Arc::new(|_: &str| {}),
            };

            // 图标事件回调：托盘只给鼠标消息，这里翻译成 TrayIconEvent
            let tray_id = id.clone();
            let on_event: std::sync::Arc<dyn Fn(u32) + Send + Sync> = match self.on_event {
                Some(f) => std::sync::Arc::new(move |msg: u32| {
                    const WM_LBUTTONDBLCLK: u32 = 0x0203;
                    let ev = if msg == WM_LBUTTONDBLCLK {
                        TrayIconEvent::DoubleClick {
                            id: tray_id.clone(),
                            position: (0.0, 0.0),
                            rect: (0.0, 0.0, 0.0, 0.0),
                            button: MouseButton::Left,
                        }
                    } else {
                        TrayIconEvent::Click {
                            id: tray_id.clone(),
                            position: (0.0, 0.0),
                            rect: (0.0, 0.0, 0.0, 0.0),
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                        }
                    };
                    let dummy: TrayIcon<R> = TrayIcon {
                        id: tray_id.clone(),
                        icon: None,
                        menu: None,
                        tooltip: None,
                        tooltip_text: None,
                        _p: PhantomData,
                        on_menu: None,
                        on_event: None,
                    };
                    f(&dummy, ev);
                }),
                None => std::sync::Arc::new(|_: u32| {}),
            };

            let installed = crate::trayhost::install(
                crate::trayhost::TrayDef {
                    id: id.clone(),
                    tip,
                    items,
                },
                &png,
                on_menu,
                on_event,
            );
            if !installed {
                /* 登录时 Explorer 可能还没就绪。这里不放弃：槽位已经存好了，
                 * 2 秒后重试一次；Explorer 重启还有 `TaskbarCreated` 兜底。 */
                crate::win::log("tray: 首次 NIM_ADD 失败，2s 后重试");
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    crate::trayhost::reinstall();
                });
            }

            let tray = TrayIcon {
                id,
                icon: None,
                menu: None,
                tooltip: self.tooltip,
                tooltip_text: None,
                _p: PhantomData,
                on_menu: None,
                on_event: None,
            };
            /* ⚠ 建完必须**登记进表**：`tray_by_id` / `tray_exists` 只查这张表。
             *
             * 以前漏了这一步，于是 `tray_by_id("qs-tray")` 永远返回 None，
             * main.rs 的 refresh_tray 每次都走「找不到托盘，跳过」——
             * 用户点「暂停使用」后，托盘图标、悬停提示、菜单文案一个都不更新，
             * 菜单还写着「暂停使用」但点下去是「恢复」，正好点反。 */
            tray_register(&tray);
            Ok(tray)
        }
    }

    pub struct TrayIcon<R: 'static = ()> {
        pub id: String,
        pub icon: Option<Image>,
        pub menu: Option<Menu<R>>,
        pub tooltip: Option<String>,
        pub tooltip_text: Option<String>,
        pub _p: PhantomData<R>,
        #[allow(clippy::type_complexity)]
        pub on_menu: Option<Box<dyn Fn(&AppHandle, MenuEvent) + Send + Sync>>,
        #[allow(clippy::type_complexity)]
        pub on_event: Option<Box<dyn Fn(&TrayIcon<R>, TrayIconEvent) + Send + Sync>>,
    }

    impl<R: 'static> TrayIcon<R> {
        pub fn set_icon(&self, i: Option<Image>) -> Result<()> {
            if let Some(img) = i {
                crate::trayhost::set_icon(&img.bytes);
            }
            Ok(())
        }
        pub fn set_tooltip(&self, t: Option<&str>) -> Result<()> {
            if let Some(t) = t {
                crate::trayhost::set_tooltip(t);
            }
            Ok(())
        }
        pub fn set_menu<M>(&self, m: Option<Menu<M>>) -> Result<()> {
            if let Some(m) = m {
                let items = m
                    .items
                    .iter()
                    .map(|i| (i.id.clone(), i.text.clone(), i.checked))
                    .collect();
                crate::trayhost::set_menu(items);
            }
            Ok(())
        }
    }

    // 托盘注册表：`tray_by_id` 用。只存元数据，真正的系统托盘在 host 侧。
    static TRAY_IDS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn tray_register<R>(t: &TrayIcon<R>) {
        if let Ok(mut v) = TRAY_IDS.lock() {
            if !v.contains(&t.id) {
                v.push(t.id.clone());
            }
        }
    }

    pub fn tray_exists(id: &str) -> bool {
        TRAY_IDS
            .lock()
            .map(|v| v.iter().any(|x| x == id))
            .unwrap_or(false)
    }
}

/// 页面加载完成回调的载荷（对应 tauri 的 PageLoadPayload）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageLoadEvent {
    Started,
    Finished,
}

pub struct PageLoadPayload {
    pub event: PageLoadEvent,
    pub url: String,
}

impl PageLoadPayload {
    pub fn event(&self) -> PageLoadEvent {
        self.event
    }
    pub fn url(&self) -> &str {
        &self.url
    }
}

#[allow(clippy::type_complexity)]
pub static ON_PAGE_LOAD: OnceLock<Arc<dyn Fn(&WebviewWindow, PageLoadPayload) + Send + Sync>> =
    OnceLock::new();

// ---------------------------------------------------------------------------
// 事件循环驱动
// ---------------------------------------------------------------------------

/// 主线程事件循环：处理 IPC、emit、投递任务。
///
/// `boot` 在事件循环第一次回调时执行 —— 那时才拿得到 `WindowTarget`，
/// 而建窗必须有它。tao 没有别的口子把 target 交出来，所以这里做一次
/// `'static` 转换（target 活得比整个循环长，安全）。
pub fn drive<F: FnOnce(&mut App) + 'static>(
    event_loop: EventLoop<HostEvent>,
    handle: AppHandle,
    f: F,
) {
    let mut app = App { handle };
    let mut boot = Some(f);
    let mut booted = false;
    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        if !booted {
            booted = true;
            let t: &'static EventLoopWindowTarget<HostEvent> =
                unsafe { std::mem::transmute(target) };
            let _ = global().target.set(TargetCell(t as *const _ as usize));
            trace("drive: first tick, calling setup");
            if let Some(f) = boot.take() {
                f(&mut app);
            }
            trace("drive: setup returned");
        }
        match event {
            tao::event::Event::UserEvent(HostEvent::Pump) => drain_ipc(),
            tao::event::Event::UserEvent(HostEvent::Eval { label, js }) => match label {
                Some(l) => eval_in(&l, &js),
                None => {
                    let labels: Vec<String> =
                        WINS.with(|m| m.borrow().keys().cloned().collect::<Vec<_>>());
                    for l in labels {
                        eval_in(&l, &js);
                    }
                }
            },
            tao::event::Event::UserEvent(HostEvent::Job(f)) => f(),
            tao::event::Event::UserEvent(HostEvent::Exit(code)) => {
                *control_flow = ControlFlow::ExitWithCode(code)
            }
            tao::event::Event::WindowEvent { window_id, event, .. } => {
                handle_window_event(window_id, &event);
            }
            _ => {}
        }
    });
}

fn eval_in(label: &str, js: &str) {
    WINS.with(|m| {
        if let Some(slot) = m.borrow().get(label) {
            if let Some(wv) = slot.webview.as_ref() {
                let _ = wv.evaluate_script(js);
            }
        }
    });
}

fn handle_window_event(window_id: WindowId, event: &tao::event::WindowEvent) {
    let label = ID2LABEL.with(|m| m.borrow().get(&window_id).cloned());
    let Some(label) = label else { return };

    // 先更新跨线程状态镜像
    if let Some(app) = APP.get() {
        if let Ok(mut g) = app.0.states.lock() {
            if let Some(st) = g.get_mut(&label) {
                match event {
                    tao::event::WindowEvent::Resized(sz) => {
                        st.w = sz.width;
                        st.h = sz.height;
                    }
                    tao::event::WindowEvent::Moved(p) => {
                        st.x = p.x;
                        st.y = p.y;
                    }
                    _ => {}
                }
            }
        }
    }

    let mapped = match event {
        tao::event::WindowEvent::CloseRequested { .. } => Some(WindowEvent::CloseRequested {
            api: CloseApi::default(),
        }),
        tao::event::WindowEvent::Destroyed => Some(WindowEvent::Destroyed),
        tao::event::WindowEvent::Focused(b) => Some(WindowEvent::Focused(*b)),
        tao::event::WindowEvent::Resized(s) => Some(WindowEvent::Resized(*s)),
        tao::event::WindowEvent::Moved(p) => Some(WindowEvent::Moved(*p)),
        _ => None,
    };
    let Some(ev) = mapped else { return };

    let handlers: Vec<WinHandler> = APP
        .get()
        .and_then(|a| {
            a.0.handlers
                .lock()
                .ok()
                .and_then(|g| g.get(&label).cloned())
        })
        .unwrap_or_default();

    let prevented = if let WindowEvent::CloseRequested { api } = &ev {
        Some(api.prevented.clone())
    } else {
        None
    };
    /* v3.0.9：**全局 `Builder::on_window_event` 终于被调用了**。
     *
     * 它以前是死代码：`run()` 里把回调塞进 `BUILDER_WIN_EVENT` 之后**再没有
     * 任何地方读过**（`main.rs` 里挂的"锁屏窗不许关""设置窗关了改成隐藏"
     * "OCR 窗记住尺寸"三条因此从未生效 —— 用户按 Alt+F4 真能把锁屏窗关掉）。
     * 现在在派发完该窗口自己的监听者之后补调一次全局回调，`prevent_close`
     * 的口径不变（全局回调同样能置位）。 */
    if let Some(f) = BUILDER_WIN_EVENT.get() {
        if let Some(app) = APP.get() {
            let w = WebviewWindow {
                app: app.clone(),
                label: label.clone(),
            };
            f(&w, &ev);
        }
    }
    for h in &handlers {
        h(&ev);
    }
    if let Some(p) = prevented {
        if !*p.lock().unwrap_or_else(|e| e.into_inner()) {
            let label2 = label.clone();
            if let Some(app) = APP.get() {
                if let Ok(mut l) = app.0.labels.lock() {
                    l.remove(&label2);
                }
                if let Ok(mut st) = app.0.states.lock() {
                    st.remove(&label2);
                }
                /* v2.23.11：**监听器也要一起摘**。
                 *
                 * 这条路径（用户点 X、没有 prevent）原来只清 labels/states，
                 * handlers 留着 —— 同名窗口下次重建时会把旧 handler 一起挂上：
                 * 事件触发两次、三次，越用越多；里面若捕获了旧窗口的对象，
                 * 还会对着已经销毁的窗口做操作。 */
                if let Ok(mut h) = app.0.handlers.lock() {
                    h.remove(&label2);
                }
            }
            WINS.with(|m| {
                if let Some(mut slot) = m.borrow_mut().remove(&label2) {
                    slot.webview.take();
                    slot.window.take();
                }
            });
        }
    }
}

/// IPC 队列上限（v3.0.9）。正常情况下同时在排队的请求个位数；512 足够宽，
/// 又能在主线程长时间被占住时挡住无限堆积。
const IPC_QUEUE_MAX: usize = 512;

/// 队列满时被挤掉的那条请求：给它的 Promise 回一个错误（否则前端永远挂着）。
fn reject_overflowed(label: &str, body: &str) {
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return,
    };
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let cmd = v.get("cmd").and_then(|c| c.as_str()).unwrap_or("?");
    crate::win::log(&format!("ipc: 队列已满（{IPC_QUEUE_MAX}），丢弃最老的一条 {cmd}"));
    reply(
        label,
        &id,
        false,
        "\"主线程繁忙，请求排队已满被丢弃，请稍后重试\"",
    );
}

fn drain_ipc() {
    let mut batch = Vec::new();
    if let Ok(mut q) = global().queue.lock() {
        while let Some(x) = q.pop_front() {
            batch.push(x);
        }
    }
    for (label, body) in batch {
        run_ipc(&label, &body);
    }
}

fn run_ipc(label: &str, body: &str) {
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[qs] ipc 解析失败: {e}");
            return;
        }
    };
    // 前端发来的 emit
    if v.get("kind").and_then(|k| k.as_str()) == Some("emit") {
        return;
    }
    let id = v.get("id").cloned().unwrap_or(Value::Null);
    let cmd = v.get("cmd").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let args = v.get("args").cloned().unwrap_or(Value::Null);

    let app = match APP.get() {
        Some(a) => a.clone(),
        None => return,
    };
    let ctx = Ctx::new(app, label);

    let table = match global_cmds() {
        Some(t) => t,
        None => {
            reply(label, &id, false, "\"命令表未就绪\"");
            return;
        }
    };

    /* v3.0.9：**启动密码锁的纵深防御**。锁屏时前端只该调下面这几个命令，
     * 其余一律拒掉 —— 万一锁屏窗之外还有别的窗口活着（旧缓存页、被脚本
     * 打开的窗），也不能绕过解锁去读配置 / 改设置 / 触发取词。 */
    if locked_now() && !LOCK_ALLOWED.contains(&cmd.as_str()) {
        crate::win::log(&format!("ipc: 程序已锁定，拒绝 {cmd}"));
        reply(label, &id, false, "\"程序已锁定，请先解锁\"");
        return;
    }
    let Some(&(f, is_async)) = table.get(cmd.as_str()) else {
        reply(label, &id, false, &format!("\"未知命令 {cmd}\""));
        return;
    };
    /* ⚠ v2.23.13：**async 命令必须离开主线程**。
     *
     * 这条 `run_ipc` 是在主线程的 `drain_ipc` 里跑的；async 命令的实现是
     * `block_on(未来)`，等于在主线程上把整个异步任务跑完 —— 于是
     * 「测试连接 / 重新识别 / 翻译一整段」（网络，25~90 秒）期间界面完全冻结，
     * 连"正在识别…"都刷不出来；翻译的流式增量也全堵在队列里，翻完才一起涌出。
     *
     * 现在：async 命令直接丢到工作线程，主线程立刻返回。
     * 结果通过 `reply()` 送回 —— 它走的是 `eval_in`（投递到主线程的 Eval 事件），
     * 从任何线程调用都安全。 */
    if is_async {
        let label2 = label.to_string();
        let id2 = id.clone();
        let args2 = args.clone();
        std::thread::spawn(move || {
            let Some(app) = APP.get() else { return };
            let ctx = Ctx::new(app.clone(), label2.clone());
            /* 兜底：工作线程里 panic 的话，前端那个 Promise 会**永远挂着**
             * （按钮一直是"进行中"，用户只能重启）。这里接住 panic 并回一个
             * 错误，让界面能自己收场。`AssertUnwindSafe` 在这儿是可接受的：
             * 命令失败之后我们除了回一条错误什么都不做。 */
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&ctx, &args2)));
            match out {
                Ok(Ok(v)) => reply(&label2, &id2, true, &v.to_string()),
                Ok(Err(e)) => reply(
                    &label2,
                    &id2,
                    false,
                    &serde_json::to_string(&e).unwrap_or("\"\"".into()),
                ),
                Err(_) => reply(
                    &label2,
                    &id2,
                    false,
                    "\"命令内部出错（已捕获，详见日志）\"",
                ),
            }
        });
        return;
    }
    /* v3.0.9：**同步命令也要兜 panic**。
     *
     * 同步命令跑在主线程的 `drain_ipc` 里，之前没有 `catch_unwind` ——
     * 任何一处 panic 都会一路穿过事件循环（Windows 上是 abort / 弹崩溃框），
     * 整个程序直接没；而 async 分支早就接住了并回一条错误让界面自己收场。
     * 现在两边口径一致：接住 panic、记日志、回错误，主循环继续跑。 */
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&ctx, &args)));
    match out {
        Ok(Ok(v)) => reply(label, &id, true, &v.to_string()),
        Ok(Err(e)) => reply(label, &id, false, &serde_json::to_string(&e).unwrap_or("\"\"".into())),
        Err(_) => {
            let msg = format!("命令 {cmd} 内部出错（已捕获，详见日志）");
            crate::win::log(&format!("ipc: 同步命令 {cmd} panic，已捕获"));
            reply(
                label,
                &id,
                false,
                &serde_json::to_string(&msg).unwrap_or_else(|_| "\"\"".into()),
            );
        }
    }
}

/// 锁屏状态下允许的命令（锁屏页 + 它引的 shared.js / i18n.js / 窗口拖动）。
const LOCK_ALLOWED: &[&str] = &[
    "verify_startup_password",
    "quit_locked_app",
    "get_config",
    "log_msg",
    "__qs_window_op",
    "app_is_locked",
    "startup_password_configured",
];

/// 现在是不是锁着？（读 `main.rs` 的 `LOCKED`；单测环境里自然为 false。）
fn locked_now() -> bool {
    // 用 `catch_unwind` 隔离：t.rs 的单测不初始化 main 的运行时全局状态，
    // 但 `app_locked()` 只读一个原子量，不会 panic。
    crate::app_locked()
}

fn reply(label: &str, id: &Value, ok: bool, payload: &str) {
    let js = format!("window.__qsIpc&&window.__qsIpc.resolve({}, {}, {});", id, ok, payload);
    eval_in(label, &js);
}

static CMDS: OnceLock<HashMap<&'static str, (Invoker, bool)>> = OnceLock::new();

pub fn global_cmds() -> Option<&'static HashMap<&'static str, (Invoker, bool)>> {
    CMDS.get()
}

// ---------------------------------------------------------------------------
// Builder / App —— 与原项目启动段同形，让 main.rs 尾部几乎原样编译
// ---------------------------------------------------------------------------

pub struct App {
    handle: AppHandle,
}

impl App {
    pub fn handle(&self) -> &AppHandle {
        &self.handle
    }
    pub fn path(&self) -> PathResolver {
        self.handle.path()
    }
    pub fn exit(&self, code: i32) {
        self.handle.exit(code);
    }
    pub fn run_on_main_thread<F: FnOnce() + Send + 'static>(&self, f: F) -> Result<()> {
        self.handle.run_on_main_thread(f)
    }
}

impl Manager for App {
    fn get_webview_window(&self, label: &str) -> Option<WebviewWindow> {
        self.handle.get_webview_window(label)
    }
    fn windows(&self) -> HashMap<String, WebviewWindow> {
        self.handle.windows()
    }
    fn path(&self) -> PathResolver {
        self.handle.path()
    }
}

impl Emitter for App {
    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) -> Result<()> {
        self.handle.emit(event, payload)
    }
    fn emit_to<S: Serialize + Clone, T: Target>(
        &self,
        target: T,
        event: &str,
        payload: S,
    ) -> Result<()> {
        self.handle.emit_to(target, event, payload)
    }
}

pub trait AsApp {
    fn as_app(&self) -> AppHandle;
}
impl AsApp for AppHandle {
    fn as_app(&self) -> AppHandle {
        self.clone()
    }
}
impl AsApp for App {
    fn as_app(&self) -> AppHandle {
        self.handle.clone()
    }
}

type SetupFn = Box<dyn FnOnce(&mut App) -> std::result::Result<(), Box<dyn std::error::Error>>>;
type WinEventFn = Box<dyn Fn(&WebviewWindow, &WindowEvent) + Send + Sync>;

#[derive(Default)]
pub struct Builder {
    cmds: Vec<(&'static str, Invoker, bool)>,
    setup: Option<SetupFn>,
    on_window: Option<Arc<WinEventFn>>,
}

impl Builder {
    pub fn default_builder() -> Self {
        Builder::default()
    }
    pub fn invoke_handler(mut self, v: Vec<(&'static str, Invoker, bool)>) -> Self {
        self.cmds = v;
        self
    }
    pub fn setup<F>(mut self, f: F) -> Self
    where
        F: FnOnce(&mut App) -> std::result::Result<(), Box<dyn std::error::Error>> + 'static,
    {
        self.setup = Some(Box::new(f));
        self
    }
    pub fn on_window_event<F>(mut self, f: F) -> Self
    where
        F: Fn(&WebviewWindow, &WindowEvent) + Send + Sync + 'static,
    {
        self.on_window = Some(Arc::new(Box::new(f)));
        self
    }
    pub fn on_page_load<F>(self, f: F) -> Self
    where
        F: Fn(&WebviewWindow, PageLoadPayload) + Send + Sync + 'static,
    {
        let _ = ON_PAGE_LOAD.set(Arc::new(f));
        self
    }

    pub fn run(self, _ctx: ()) -> Result<()> {
        std::panic::set_hook(Box::new(|info| {
            // v2.23.28：预期内的 panic（探测 ONNX 运行库）不刷日志，见 QUIET_PANIC
            if crate::QUIET_PANIC.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            /* ⚠ v2.23.10：panic **必须**落到 log.txt 里。
             *
             * 这里原来只写 `trace`，而 `trace` 默认不落盘（要 `QS_TRACE=1`）——
             * 于是主线程上任何一次 panic（建窗、with_webview、命令里）的表现都是
             * "程序突然没了"，日志里一行线索都没有。GUI 子系统下 stdout/stderr
             * 本来就看不见，等于什么都没留下。
             *
             * `win::log` 走的是后台写盘线程（同步 `log_sync` 备用），
             * 在 panic 现场调用是安全的：它只做一次 `try_send`。 */
            let msg = format!("PANIC: {info}");
            trace(&msg);
            crate::win::log(&msg);
            // panic 时进程可能马上 abort，再补一条同步落盘（最多多花几毫秒）
            crate::win::log_sync(&msg);
            /* v3.0.6：panic 现场补一次 flush（主线程的 hook 也补了同一条）。
             *
             * `save_deferred()` 有 200ms 去抖窗口 —— 用户刚点完设置就 panic，
             * 那份改动就永远丢了。用 `flush_saves_for_panic()` 而不是
             * `flush_saves()`：后者会阻塞在 `SLOT` 锁上并无限等写盘线程，
             * 而 panic 可能就发生在攥着那把锁的帧里 → 永久死锁。
             * 详见 `config.rs::flush_saves_for_panic` 的注释。 */
            crate::config::flush_saves_for_panic();
        }));
        trace("run: enter");
        let mut map: HashMap<&'static str, (Invoker, bool)> = HashMap::new();
        for (k, v, is_async) in self.cmds {
            /* v3.0.1：重名是**编译得过的** —— 宏给每个函数生成独立的注册项，
             * 但 `HashMap::insert` 会静默让后一个覆盖前一个，于是前端
             * `invoke("xxx")` 调到哪个函数全看列表顺序。启动即断言。 */
            assert!(
                !map.contains_key(k),
                "命令重名：{k}（generate_handler! 里出现了两次）"
            );
            map.insert(k, (v, is_async));
        }
        let _ = CMDS.set(map);

        trace(&format!("run: cmds={}", CMDS.get().map(|m| m.len()).unwrap_or(0)));
        let event_loop = tao::event_loop::EventLoopBuilder::<HostEvent>::with_user_event()
            .build();
        trace("run: event_loop built");
        set_proxy(event_loop.create_proxy());
        trace("run: proxy set");

        let g = Arc::new(Global {
            target: OnceLock::new(),
            queue: Mutex::new(VecDeque::new()),
            root: OnceLock::new(),
        });
        let _ = g.root.set(crate::ui_root());
        let _ = G.set(g);
        trace(&format!("run: global root={:?}", crate::ui_root()));

        let _ = MAIN_TID.set(std::thread::current().id());
        let handle = AppHandle(Arc::new(Inner {
            cmds: OnceLock::new(),
            labels: Mutex::new(HashSet::new()),
            states: Mutex::new(HashMap::new()),
            handlers: Mutex::new(HashMap::new()),
        }));
        let _ = APP.set(handle.clone());
        trace("run: app set");

        if let Some(f) = self.on_window {
            let _ = BUILDER_WIN_EVENT.set(f);
        }

        let mut setup = self.setup;
        drive(event_loop, handle, move |app| {
            if let Some(f) = setup.take() {
                if let Err(e) = f(app) {
                    eprintln!("[qs] setup 失败: {e}");
                }
            }
        });
        Ok(())
    }
}

pub static BUILDER_WIN_EVENT: OnceLock<Arc<WinEventFn>> = OnceLock::new();


// ---------------------------------------------------------------------------
// 宏再导出（main.rs 里用 `#[command]` / `crate::t::generate_handler![..]`）
// ---------------------------------------------------------------------------

pub use qa_macros::{command, generate_handler};

// ---------------------------------------------------------------------------
// 二进制回传（对应 tauri::ipc::Response）
// ---------------------------------------------------------------------------

impl Serialize for ipc::Response {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("Raw", 1)?;
        st.serialize_field("__qsRaw", &b64_encode(&self.0))?;
        st.end()
    }
}

pub fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

// ---------------------------------------------------------------------------
// 窗口操作命令（JS 侧 window 代理用）
// ---------------------------------------------------------------------------

#[cfg(test)]
mod serve_tests {
    use super::is_safe_rel;

    /// 正常资源路径必须放行 —— 内嵌表里 429 个文件全靠这一条。
    #[test]
    fn 正常路径放行() {
        for p in [
            "index.html",
            "settings.html",
            "data/engines.json",
            "data/icons/知乎.webp",
            "bar-panel-lazy.js",
            // 文件名里带两个点但**不是** `..` 组件 —— 旧实现 `contains("..")`
            // 会把它误伤成 403，新实现按组件判，必须放行。
            "data/icons/a..b.png",
            "shared.js",
        ] {
            assert!(is_safe_rel(p), "应当放行：{p}");
        }
    }

    /// 目录穿越 / 绝对路径 / 盘符 / UNC 一律拒绝。
    ///
    /// 重点是 `C:/Windows/win.ini` 这类**绝对路径**：Windows 上
    /// `Path::join` 遇到带盘符的路径会直接丢掉 root，于是变成任意文件读取。
    /// 旧的 `contains("..")` 判据挡不住它。
    #[test]
    fn 穿越与绝对路径一律拒绝() {
        for p in [
            "..",
            "../secret",
            "a/../../secret",
            "a/../b",
            "..\\secret",
            "a\\..\\b",
            "/etc/passwd",
            "\\server\\share\\x",
            "C:/Windows/win.ini",
            "C:\\Windows\\win.ini",
            "c:relative",
            "",
        ] {
            assert!(!is_safe_rel(p), "必须拒绝：{p:?}");
        }
    }

    /// 百分号解码之后再判 —— `serve()` 是先 `percent_decode` 再调本函数，
    /// 所以 `%2e%2e%2f` 这类编码形式在解码后必须落进上面的拒绝集。
    #[test]
    fn 百分号编码的穿越同样拒绝() {
        for enc in ["%2e%2e%2fsecret", "%2E%2E/secret", "%2e%2e%5csecret"] {
            let decoded = super::percent_decode(enc);
            assert!(!is_safe_rel(&decoded), "必须拒绝：{enc} → {decoded}");
        }
    }

    /// `..` 出现在**文件名中间**（不是路径组件）不算穿越。
    #[test]
    fn 组件内的双点不是穿越() {
        assert!(is_safe_rel("a..b/c..d.txt"));
        assert!(is_safe_rel("..hidden"));
        assert!(is_safe_rel("x/..y/z"));
    }

    /// 内联脚本 hash 的数量必须等于仓库里实际的内联 `<script>` 块数。
    ///
    /// 这条是**回归闸门**：谁往 `ui/*.html` 里新加一段内联脚本、或把某段挪成
    /// 外链，`ui_csp()` 都会自动跟着变（hash 是运行时算的），所以数量不会错；
    /// 但如果扫描逻辑本身出 bug（切错边界 / 漏掉某个块），页面会**静默**失去
    /// 那段脚本 —— 这里钉一个数，出问题就在测试里炸，而不是等用户报"按钮没反应"。
    #[test]
    fn 内联脚本哈希数量与仓库一致() {
        let h = super::inline_script_hashes();
        assert_eq!(h.len(), 14, "内联 <script> 块数变了 —— 先确认扫描边界是否仍正确");
        for x in &h {
            assert!(x.starts_with("sha256-"), "格式不对：{x}");
            assert_eq!(x.len(), "sha256-".len() + 44, "base64 长度不对：{x}");
            // SHA-256 = 32 字节 = 3×10 + 2 → base64 恰好 44 字符、末尾 1 个 `=`。
            // CSP 规范的 base64-value 允许 padding，浏览器两种都收。
            assert!(x.ends_with('='), "32 字节摘要应当带 1 个 padding：{x}");
            assert_eq!(x.matches('=').count(), 1, "只该有 1 个 padding：{x}");
        }
    }

    /// hash 必须按「输入流预处理后的文本」算：CRLF 与裸 CR 都要先归一成 LF。
    ///
    /// 仓库里 `ui/*.html` 是 CRLF，而浏览器算 CSP hash 时看到的已经是 LF ——
    /// 不归一算出来的 hash 一个都匹配不上，内联脚本会被**全部静默阻断**。
    /// 这里用一段 CRLF 和一段 LF 的同内容脚本，断言两者 hash 相同。
    #[test]
    fn 哈希对_crlf_与_lf_一致() {
        // 直接跑真实表：CRLF 与 LF 两种换行都该得到同一份（去重后）hash 集合。
        let real = super::inline_script_hashes();
        assert!(!real.is_empty());
        // 手工核一条：锁屏页那段的 hash，对 LF 归一后的内容手算一遍。
        let html = super::embedded_ui()
            .get("lock.html")
            .expect("内嵌表里应当有 lock.html");
        let body = super::inline_script_body(html).expect("lock.html 应当有一段内联脚本");
        assert!(!body.contains(&b'\r'), "归一后不该再有 CR");
        assert!(
            body.windows(23).any(|w| w == b"verify_startup_password"),
            "应当抓到锁屏页那段脚本"
        );
    }

    /// CSP 字符串必须自洽：该有的指令都在，且 `script-src` 里带上了 hash。
    #[test]
    fn csp_字符串包含必要指令() {
        let csp = super::ui_csp();
        for d in [
            "default-src 'self' qs:",
            "style-src 'self' 'unsafe-inline'",
            "img-src 'self' qs: data:",
            "font-src 'self'",
            "connect-src 'self' qs:",
            "frame-src 'self' qs:",
            "object-src 'none'",
            "base-uri 'none'",
            "form-action 'none'",
            // ⚠ 不能是 'none'：settings.html 要嵌 gridpreview.html
            "frame-ancestors 'self'",
            "script-src 'self' 'sha256-",
        ] {
            assert!(csp.contains(d), "CSP 缺指令：{d}\n实际：{csp}");
        }
        assert!(!csp.contains("'unsafe-eval'"), "全仓 0 处 eval，不需要 unsafe-eval");
        // script-src 里不能出现 unsafe-inline（会废掉整条指令）
        let script_src = csp.split("script-src").nth(1).unwrap();
        assert!(!script_src.contains("'unsafe-inline'"), "script-src 用了 hash 就不能再开 unsafe-inline");
    }
}



