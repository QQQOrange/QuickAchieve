//! 配置持久化：`<exe>\Quick Achieve data\config.json`（v1.4.0 起便携 + 全加密）

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::imgsearch;

pub const APP_DIR: &str = "QuickAchieve";

/* ══════════════════════════════════════════════════════════════════════
 * v1.4.0：`LOCKED` —— 「主文件解不开」时**禁止任何写盘**
 *
 * 场景：换过 Windows 用户/机器（或者 backup.key 丢了），本地 config.json
 * 是用备份密码加密的、现在没钥匙。这时程序只能带着默认配置跑。
 *
 * 如果不拦住写盘：`load()` 一看"主文件不可用"就 `save_to` 一份默认配置，
 * 把那份**完好但解不开**的加密配置直接覆盖掉 —— 用户一旦想起密码，
 * 数据已经没了。这比"这次没读到设置"严重一万倍。
 *
 * 所以只要出现过"解不开"，整个进程内 `save` 一律拒绝（日志留痕），
 * 用户的文件原样躺着，等他把密码填回来（或从云端恢复）再说。
 * ══════════════════════════════════════════════════════════════════════ */
static LOCKED: AtomicBool = AtomicBool::new(false);

/// v2.23.17：这一轮启动是不是「从备份救回来的」。
///
/// 是的话，读完配置要**强制写回主文件** —— 否则那份坏掉的 `config.json`
/// 会一直躺在原地，下次启动再走一遍同样的救援（用户看到"每次启动都丢设置"）。
static RECOVERED: AtomicBool = AtomicBool::new(false);

/// 这一次启动是不是"从滚动备份救回来的"（读一次就复位）。
///
/// 给 `init_state` 判断"全新安装"用：从备份恢复出来的配置**不算**全新安装，
/// 不该给用户弹"第一次使用"的引导。
pub fn was_recovered_from_backup() -> bool {
    RECOVERED.load(Ordering::SeqCst)
}

/// 本次运行是不是处于「主文件解不开、已锁写」的状态（设置页可以据此提示）。
pub fn is_locked() -> bool {
    LOCKED.load(Ordering::SeqCst)
}

/// 用户**显式选择**恢复/导入一份配置后，解除"主文件解不开"的锁写。
///
/// 锁写的本意是防止"带着默认配置跑一次，把唯一一份密文覆盖掉"。
/// 但用户在设置里手动选了一份备份、确认恢复，是明确要覆盖当前坏文件的
/// 意思 —— 此时还拒绝写盘，就会变成"恢复成功、重启回滚"，正是用户报的
/// 一类"设置改了不生效"。坏文件在校验失败时已由 `preserve_broken` 留档，
/// 这里只放行 save_to，不直接写任何东西。
pub fn unlock_after_explicit_restore() {
    if LOCKED.swap(false, Ordering::SeqCst) {
        crate::win::log("config: 用户显式恢复备份 —— 解除锁写");
    }
}

/// 程序版本 —— **直接取自 `Cargo.toml`**，不手写。
///
/// # ⚠ 为什么改成这样（r80i 修的 bug）
///
/// 这里原来是手写的 `"1.0.0"`。发 v1.1.0 时我只改了 `Cargo.toml` /
/// `tauri.conf.json` / `package.json` 三处，**漏了这里** —— 于是：
///   · 关于页显示 "v1.0.0"
///   · 界面右下角显示 "v1.0.0"
///   · 而 exe 的版本资源是 1.1.0（那个来自 tauri.conf.json）
/// 用户直接看到"桌面版本的版本号没有更新"。
///
/// 手写版本号就是这么容易漏 —— 所以改成编译期从 `CARGO_PKG_VERSION` 取，
/// 它由 cargo 根据 `Cargo.toml` 自动注入，**根本不可能写错**。
/// 以后升版本只需要改 `Cargo.toml` 一处（另外两处是给打包/前端用的）。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 开发者。「关于」页要显示出来（用户明确要求）。
pub const DEVELOPER: &str = "QQQOrange";

/// 这一版被**构建出来**的本地时间，形如 `2026-10-12 22:30:00`。
///
/// 由 `build.rs` 算出并注入（见那边的 `build_stamp::now_local`）。用
/// `option_env!` 是为了让「没有构建脚本的场合」（比如 rust-analyzer 单文件
/// 分析、或有人直接把 src 拖进别的工程）也能编译过 —— 那种情况下少一行信息，
/// 比编译不过强。
pub const BUILT_AT: &str = match option_env!("QS_BUILD_STAMP") {
    Some(s) => s,
    None => "未知",
};

/// 横条默认放这几个（和浏览器版一致）
pub const DEFAULT_BAR: &[&str] = &[
    "百度",
    "Google",
    "必应",
    "百度翻译",
    "知乎",
    "哔哩哔哩",
    "淘宝",
];

/// 选中文字丢给 AI 时，默认在后面追加的这句话。
/// 光把一段话扔给 AI，它常常回一句"好的，请问你想让我做什么"；补一句意图明确的
/// 后缀，点完图标就是一份完整的提问，AI 直接开始干活。
pub const DEFAULT_AI_SUFFIX: &str = "请解释一下这句话的意思，并说明它可能的出处或语境。";

/// 横条列表里代表「分隔线」的哨兵元素。
///
/// 把它做成 bar_list 里的一个普通元素、而不是单独的配置项，有两个好处：
///   ① 存档格式一个字都不用改，老配置照读，也不用写迁移代码；
///   ② 「分隔线往左挪一格」和「引擎往左挪一格」变成同一件事，排序逻辑只写一份。
/// 引擎名不可能正好是一个竖线，所以当哨兵不会误伤真引擎。
pub const SEP: &str = "|";

/// 横条列表里代表「OCR 按钮」的哨兵元素。
///
/// 为什么 OCR 也要当"横条成员"：用户要求**它在横条里的位置可以自定义**，
/// 而"位置自定义"天然就等于"和其它引擎一起拖"。塞进 bar_list 参与同一套排序，
/// 就不用为它单写一套「上下移动」按钮，也不用在设置页给它单开一个列表。
/// 渲染时遇到这个哨兵就画 OCR 按钮而不是引擎图标。
///
/// 和 `SEP` 同理：引擎名不可能正好是这一串，当哨兵不会误伤真引擎。
/// 前端 `window.QS_OCR` 必须与本常量保持一致。
pub const BAR_OCR: &str = "@ocr";

/// r61：横条上那顆「识图搜索」按钮的哨兵。
///
/// 用户原话：「识图搜索加入了横条，但是我在引擎页面横条上的引擎这里没有看到识图
/// 搜索的按钮，而且我希望识图搜索的那个图标也能够自己换。」
///
/// 所以它和 `BAR_OCR` 一样：能出现在「横条上的引擎」列表里、能用 `pick_icon`
/// 换图标（overrideIcons 的键就是这一串）。
/// v2.23.3：**万能框选**的哨兵 —— 框完先不做事，弹动作条让你挑。
///
/// 和 `BAR_OCR` / `BAR_IMG` / `BAR_TRANS` / `BAR_QR` 完全同一套机制：
/// 能进 `bar_list`、能进网格页、能换图标、能被移出。
///
/// # 它和那几个具体功能的关系
///
/// 用户要求（原话）：「当前的逻辑其实还挺好的，可以设置一个万能框选，框选之后，
/// 就会像现在一样提示你要识图还是要识别文字，还是要翻译，还是要做二维码。」
/// 以及随后的补充：「要注意这个功能，要能够加入横条和网格页。」
///
/// 所以 v2.23.3 之后的分工是：
///   · `@ocr` / `@img` / `@qr` —— **打开哪个就只做哪个**，框完直接执行；
///   · `@any`                —— **万能框选**：框完弹动作条（识别 / 翻译 / 识图 /
///     二维码 / 复制图片），挑一个再执行。
///
/// 也就是说"选择框"从"每次都要过一遍"变成了"你自己摆出来才出现"。
/// 前端 `window.QS_ANY` 必须与本常量保持一致。
pub const BAR_ANY: &str = "@any";

/// 「收藏这段文字」的哨兵（v2.23.71）。
///
/// 它和 `@ocr` / `@img` / `@any` 一样是**横条的一等成员**：
/// 能加进 `bar_list`、能移出、能在设置页里按同样的一行显示。
pub const BAR_FAVQUICK: &str = "@favquick";

/// 前端 `window.QS_IMG` 必须与本常量保持一致。
pub const BAR_IMG: &str = "@img";

/// v1.5.16：横条上「翻译」按钮的哨兵。
///
/// 和 `BAR_OCR` / `BAR_IMG` 完全同一套机制：能出现在「横条上的引擎」列表里、
/// 位置可拖动、能用 `pick_icon` 换图标（overrideIcons 的键就是这一串）。
/// 前端 `window.QS_TRANS` 必须与本常量保持一致。
pub const BAR_TRANS: &str = "@trans";

/// 包裹符号按钮的哨兵：它是一等横条成员（可拖、可移出、可加进网格页），
/// 和 `@ocr` / `@trans` 同一套待遇。
pub const BAR_WRAP: &str = "@wrap";

/// v2.12.0：二维码解析哨兵（前端 `window.QS_QR` 必须与之一致）。
///
/// 和 `BAR_OCR` / `BAR_IMG` 完全同一套机制：能进 `bar_list`、能进网格页、
/// 能换图标、能被移出。点击由前端分发到 `qr_start`。
pub const BAR_QR: &str = "@qr";

/// v2.12.2：二维码**生成**哨兵。和 `BAR_QR`（解析）是两格、两个图标：
/// 解析"看出码里写了什么"，生成"把手里这段内容变成一个码"。
pub const BAR_QRMAKE: &str = "@qrmake";

/// 文本处理的前缀：具体功能写在冒号后面（`@txt:trim` / `@txt:case:upper`…）。
///
/// 为什么不做成 `@txt` 一颗 + 设置里再选是哪一件：用户明确要求
/// 「每个文本处理子功能都必须能够单独添加到网格页或横条中」——
/// 名字里带 op 才能让「去空格」和「转大写」**同时**待在横条上，各管一件事。
pub const BAR_TEXT: &str = "@txt";

/// 是不是「文本处理」哨兵（`@txt:<op>`）。
pub fn is_text_sentinel(n: &str) -> bool {
    n.strip_prefix(BAR_TEXT)
        .map(|rest| rest.starts_with(':') && rest.len() > 1)
        .unwrap_or(false)
}

/// 是不是「绑定具体模型的格子」哨兵（`@ocr:<id>` / `@ocr:a+b` / `@img:<id>` / `@trans:<id>`）。
///
/// # 为什么配置层必须认识它（v2.13.1）
///
/// 这类名字**本来就能进网格页**（`set_grid_items` 只做形状净化），但横条那三处
/// 判据（`is_bar_sentinel` / `toggle_bar_engine_impl` / `renderBar`）一直只认
/// 裸哨兵 `@ocr`：
///   · 设置页「添加到横条 → 文字识别模型 → 百度云」**点了没反应**（准入被拒）；
///   · 就算硬写进配置，读配置时会被 `prune_undefined_bar_engines` 当成
///     "孤儿条目"**删掉**（用户看到的：加了、重启没了）；
///   · 前端还会把它当普通引擎画，点下去发 `open_search(engine="@ocr:baidu")`，
///     后端拒掉 —— 又一次"点了没反应"。
///
/// 三处都补上之后，绑定格子才真正是横条的一等成员。同样**不校验 id 是否存在**：
/// 模型表在 main.rs / ocr_engines.rs 里，配置层不认识；执行时找不到自然会说明。
pub fn is_model_sentinel(n: &str) -> bool {
    [BAR_OCR, BAR_IMG, BAR_TRANS].iter().any(|base| {
        n.strip_prefix(base)
            .map(|rest| rest.starts_with(':') && rest.len() > 1)
            .unwrap_or(false)
    })
}

/// 是不是「单项包裹符号」哨兵（`@wrap:<key>`，v2.11.0）。
///
/// 和 [`is_text_sentinel`] 同一套口径：只认「前缀 + 冒号 + 非空 id」，
/// **不校验 id 是否存在**。为什么不在配置层校验：
///   · 符号表（12 组）在 `main.rs` 的 `WRAP_PAIRS` 里，配置层不认识它，
///     抄一份过来必然分叉；
///   · 更要命的是"校验通过才让存"会让**移出**也被拦 —— 用户就再也删不掉
///     一条已经失效的哨兵（只能手改 config.json，和文档注释里那条教训一样）。
/// 真伪由执行端负责：`wrap_text` 遇到不认识的 key 会返回「不认识的符号类型」。
pub fn is_wrap_sentinel(n: &str) -> bool {
    n.strip_prefix(BAR_WRAP)
        .map(|rest| rest.starts_with(':') && rest.len() > 1)
        .unwrap_or(false)
}

/// 用户自己加的搜索引擎。
///
/// 只存「名字 + URL 模板 + 分类」几样东西。图标故意不放进这个结构 ——
/// 它复用既有的「按引擎名换图标」机制（`overrides`），于是：
///   · 换图标、恢复默认图标这些功能立刻对新引擎生效，一行都不用改；
///   · 备份 / WebDAV 同步也不用为它单开一条通路。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CustomEngine {
    /// 显示名，也是引擎的唯一标识（不能和内置引擎重名）
    pub name: String,
    /// URL。`kind=search` 时它是**模板**，必须含 `%s`（查询词会先做 URL
    /// 编码再替换进去）；`kind=open` 时它是**终点**，原样打开。
    pub url: String,
    /// 归到哪个分类下。填「AI 工具」就会被当成 AI 引擎 —— 自动追加提问后缀、
    /// 自动把整份提问放进剪贴板。
    pub category: String,
    /// 这个引擎是哪一类：`search` = 拿选中的词去搜；`open` = 直接打开指定页面；
    /// `hotkey` = 点了把一串按键模拟发给前台软件（不碰浏览器）。
    ///
    /// 老配置里没有这个字段 → `Search`（历史行为：自定义引擎一直是要带 %s
    /// 的搜索入口）。见 [`EngineKind`]。
    pub kind: EngineKind,
    /// `kind=hotkey` 时的按键序列，例如 `ctrl+shift+t`、`alt+tab`、`f5`。
    /// 两类别的引擎这里是空串。解析与合成在 `win::send_hotkey`。
    pub hotkey: String,

    /* ---------------- r58：快捷键引擎的「绑定应用」 ---------------- */
    /// 开不开「先确保这个应用在跑，再发快捷键」这套逻辑。
    ///
    /// 用户原话：「绑定应用，作用是一个快捷键……软件内部要先确定这个应用真的
    /// 已经打开了，如果打开了就直接把这个快捷键给运用出来，如果没有打开，那就
    /// 先打开这个应用，然后再实行快捷键。每一个快捷键引擎都要添加一个这个逻辑
    /// 的开关。」
    ///
    /// 所以它是一个**开关**而不是"配了就一定生效"：用户可能就想要"不管应用在
    /// 不在，直接把键发出去"（比如那个键是全局热键，应用自己在后台收）。
    /// 关掉时行为与本功能不存在之前**完全一样**。
    #[serde(default)]
    pub bind_app: bool,
    /// 绑定的应用（exe / 快捷方式路径）。`bind_app=false` 时忽略。
    ///
    /// 判"是不是同一个应用"按**文件名**比，不按全路径（见 `win::exe_name_of`
    /// 的注释：同一个程序可能从快捷方式、更新后的新目录启动）。
    #[serde(default)]
    pub app_path: String,
    /// 拉起这个应用时要不要**以管理员身份**运行（走 `ShellExecuteW` 的
    /// `runas` 动词，会弹 UAC）。
    ///
    /// 用户原话：「也要可选是否以管理员方式打开该应用」。
    /// ⚠ 只影响"由我们拉起来"的那一次；应用已经在跑时不会去动它的权限。
    #[serde(default)]
    pub app_admin: bool,
    /// 「启动应用 → 发快捷键」之间**额外再等多少毫秒**（r76）。
    ///
    /// 用户原话：「如果一个软件没打开，但我这个快捷键是绑定这个软件的，那么就会
    /// 先打开这个软件，再按快捷键，那么打开软件与按快捷键之间中间有一个时差，
    /// 那么这个时间是可以在设置当中自己设置的」。
    ///
    /// 默认 **900**：窗口建出来 ≠ 能收键盘（程序还在读配置/建 UI/加载数据），
    /// 早就为了"第一次点没反应"加过一拍 900ms 的等待，那一拍以前是写死的。
    /// 现在它变成可调的：
    ///   · 大型软件（IDE / 设计软件）常常 900ms 不够 → 调大；
    ///   · 小工具秒开 → 调小，甚至 0，少等一瞬。
    /// ⚠ 只对「**本次由我们拉起来**」的应用生效 —— 本来就在跑的不用等
    ///   （它早就初始化完了）。与 `app_admin` 一样只对快捷键类引擎有意义，
    ///   其余类恒为 0（见 `clean_custom_engine`）。
    #[serde(default = "default_app_launch_delay")]
    pub app_launch_delay: u32,
    /// **触发这个快捷键时，要不要把目标应用的主窗口调到前台。**
    ///
    /// # 用户原话（这一版新增开关的直接原因）
    ///
    /// 「如果这个软件已经存在于后台，那没有必要说我触发这个快捷键的时候把这个
    ///   快捷键给换出来。比如说我设置了一个 alt+a 的微信截图快捷键，那微信在
    ///   后台挂着的时候，那就算它需要检测微信留存，那没有必要把微信的窗口换
    ///   出来，然后再 alt+a。」
    ///
    /// 「在每一个快捷引擎里面添加个按钮，打开这个按钮之后，点击这个快捷引擎
    ///   图标触发快捷键会把主窗口打开，如果把这个按钮关闭，那么触发快捷引擎
    ///   功能就不会把相应软件的主窗口打开。」
    ///
    /// # 两种语义（`false` 是默认，也是用户的主要诉求）
    ///
    ///   · **`false`（默认）** —— 应用**已经在跑**就**不动它的窗口**：
    ///     直接把按键注入给系统，由系统路由。适合"后台常驻、靠全局热键响应"
    ///     的工具（微信截图、章鱼速贴、各种截图/剪贴板工具）。
    ///     应用**没在跑**时仍然会拉起来（不然按键无处可去），
    ///     那种情况把它带到前台是合理的 —— 用户刚"打开"它。
    ///
    ///   · **`true`** —— 每次触发都把目标窗口抢到前台再发键。
    ///     适合"必须在那个窗口里才生效"的程序（老式 Win32 菜单命令、
    ///     只吃局部热键、或者用户就是想看着它执行）。
    ///
    /// ⚠ 为什么默认 `false` 而不是 `true`：`true` 会**打断用户手上的事**
    ///   （他正打字、正在别的窗口操作），而这个引擎的全部意义是"不离开当前
    ///   工作就完成一件事"。真要看着目标窗口的人，自己去打开这个开关。
    ///
    /// ⚠ 只对快捷键类有意义（`clean_custom_engine` 会把其它类强制成默认值）。
    #[serde(default)]
    pub app_bring_front: bool,
}

impl Default for CustomEngine {
    fn default() -> Self {
        Self {
            name: String::new(),
            url: String::new(),
            category: String::new(),
            kind: EngineKind::Search,
            hotkey: String::new(),
            bind_app: false,
            app_path: String::new(),
            app_admin: false,
            app_launch_delay: default_app_launch_delay(),
            // r90：默认**不**把目标窗口调到前台（用户的主要诉求）
            app_bring_front: false,
        }
    }
}

/// 引擎的三个种类 ——「跳转过去触发搜索」「直接打开指定页面」「模拟一串按键」。
///
/// 内置 engines.json 的每个条目也带同名字段（`kind: "search" | "open" | "hotkey"`，
/// 缺省按 URL 里有没有 `%s` 推断）。三类的区别贯穿全链：
///   · 数据：search 的 url 带 `%s`；open 不带；hotkey 的 url 为空、按键序列放 `hotkey` 字段；
///   · 界面：面板格子 / 横条气泡 / 设置列表各有「搜 / 开 / 键」徽标；
///   · 调用：open 不要求有选中文字；hotkey 同样不要求，点了直接合成按键。
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    /// 搜索类：选中文字（或手打关键词）后点它，跳到目标站点并自动带上搜索词
    #[default]
    Search,
    /// 直达类：不依赖选中文字，点了直接打开目标软件的指定页面
    Open,
    /// 快捷键类：不依赖选中文字，点了把 `hotkey` 里的按键序列模拟发给前台软件
    /// （例如 `ctrl+shift+t` 重新打开刚关的标签页、`win+d` 显示桌面）
    Hotkey,
}

impl EngineKind {
    /// 配置里序列化/反序列化用的字符串形式（"search" / "open" / "hotkey"）。
    pub fn as_str(&self) -> &'static str {
        match self {
            EngineKind::Search => "search",
            EngineKind::Open => "open",
            EngineKind::Hotkey => "hotkey",
        }
    }

    /// 从任意来源（内置 json / 用户填写）解析种类；不认识的一律按 search
    /// （历史默认行为，宁可多要求一个 %s，也不把搜索入口静默变成直达）。
    pub fn parse(s: &str) -> EngineKind {
        if s.trim().eq_ignore_ascii_case("open") {
            EngineKind::Open
        } else if s.trim().eq_ignore_ascii_case("hotkey") {
            EngineKind::Hotkey
        } else {
            EngineKind::Search
        }
    }
}

/// 自定义引擎没填分类时用的默认分类名
pub const DEFAULT_CUSTOM_CATEGORY: &str = "自定义";

/// 外部软件启动器：用户把第三方应用「加成一颗引擎」摆在横条上，点一下直接唤起。
///
/// 和 [`CustomEngine`]（搜索引擎）是两回事，别混：
///   · CustomEngine 的 url 带 `%s`，点它 = 拿当前选中的词去搜；
///   · ExternalApp 是**终点**（网页 / 软件协议 / 本机程序路径）；#135 起分
///     搜索 / 打开两类：搜索类的 %s 可以写在 url（网页）或 args（本机程序）里，
///     打开类不取选中文字，点一下原样打开。
///
/// 用 `id` 而不是 `name` 做键：名字用户随时能改，而改名不该让横条上那一格
/// 凭空消失（自定义引擎用 name 做键，改名就得迁移一串引用，很痛）。
/// 放进横条的哨兵是 `@app:<id>`（见 [`APP_PREFIX`]）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
#[derive(Default)]
pub struct ExternalApp {
    /// 唯一 id。横条哨兵 = `APP_PREFIX + id`，也是自定义图标的键。
    pub id: String,
    /// 显示名（随时能改，不影响横条上那一格 —— 那是按 id 钉的）
    pub name: String,
    /// 目标地址：网页 / 软件自己的协议链接（weixin:// 之类）/ 本地程序路径
    pub url: String,
    /// 用途分类（#135）：`"search"` = 搜索类（拿选中文字去搜；网页 url 必须带
    /// `%s`，本机程序则要求 args 带占位符）、`"open"` = 打开类（禁占位符，
    /// 原样打开）。空串 = 老数据没存过，由 [`app_kind_full`] 按 url / args
    /// 里有没有占位符现推，读出来永远非空。
    pub kind: String,
    /// 启动参数（v2.23.128）：只对本机程序有效，例如欧路词典的 `-w {query}`。
    /// 搜索类用 `%s` 或 `{query}` 标出选中文字的位置；打开类可以写固定参数，
    /// 但不许带占位符。网页 / 协议链接必须留空（它们没有命令行）。
    pub args: String,
    /// 以管理员身份启动本机程序（`runas`，会弹 UAC）。网页 / 协议链接无效。
    /// 欧路词典这类要往其它进程窗口里送词的工具通常需要它。
    pub admin: bool,
}


/// 「智能直达」的一条入口：软件 / 网址 / 本地文件，三类共用一个结构。
///
/// 为什么独立于 [`ExternalApp`]（外部软件）：
///   · `ExternalApp` 的 `kind` 表达的是**用途**（拿选中文字去搜 / 原样打开），
///     和"目标是软件还是网址"是两根轴，硬塞会互相打架；
///   · 直达要能存**备注**、要能表达"文件/文件夹"，这些在 `ExternalApp` 里没有；
///   · 两个列表各自排序、各自钉横条，互不影响 —— 老用户的外部软件不会因为
///     新增直达功能而被打乱。
///
/// 横条上的哨兵是 `@go:<id>`（见 [`SHORTCUT_PREFIX`]），与 `@app:<id>` 同一套路。
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
#[derive(Default)]
pub struct Shortcut {
    /// 唯一 id（随机串），横条哨兵与图标键都用它
    pub id: String,
    /// `app`（程序/快捷方式）/ `url`（网址）/ `file`（文件或文件夹）
    pub kind: String,
    /// 目标：网址原样；路径已展开 `%VAR%` 与 `~`，但**不**改成绝对路径 ——
    /// 用户写的相对写法（`%USERPROFILE%\x`）留着更容易看懂，也便于跨账号搬
    pub target: String,
    /// 显示名（横条格子上的字）
    pub name: String,
    /// 备注：网址抓网页标题、软件取程序名、文件取文件名，之后用户可改
    pub note: String,
    /// 自定义图标：data URL 或 http(s) 图片地址。
    /// 空 = 用类型默认（软件自动抠 exe 图标，网址/文件用字母徽标）
    pub icon: String,
}


/// 横条上直达入口的哨兵前缀：`@go:<id>`。
///
/// 前端 `window.QS_GO_PREFIX` 必须与本常量保持一致（见 shared.js）。
pub const SHORTCUT_PREFIX: &str = "@go:";

/// 一条外部软件的用途分类：`"search"` / `"open"`。
///
/// kind 为空（老配置、没存过这个字段）时按 url 里有没有 `%s` 现推 ——
/// 和 shared.js 的 `qsEngineKind` 对网页引擎的推断同一个口径。
///
/// v3.0.3：生产路径全走 [`app_kind_full`]（要把启动参数算进推断），
/// 这个包装**只剩单测在用** —— 标 `#[cfg(test)]` 让它不再在正式构建里
/// 报 `never used`（CI 的 clippy 门槛是 `-D warnings`）。
#[cfg(test)]
pub fn app_kind(url: &str, kind: &str) -> &'static str {
    app_kind_full(url, kind, "")
}

/// 同 [app_kind]，但把**启动参数**也算进推断：本机程序的搜索词占位符
/// 写在 args 里（-w {query}），只看 url 会把它误判成打开类。
pub fn app_kind_full(url: &str, kind: &str, args: &str) -> &'static str {
    match kind {
        "search" => "search",
        "open" => "open",
        _ => {
            if url.contains("%s") || has_query_slot(args) {
                "search"
            } else {
                "open"
            }
        }
    }
}

/// 查询占位符。%s 是网页引擎的老口径；本机程序参数额外认 {query}
/// （欧路词典的命令行就是 -w {query}，写起来比 %s 直观）。
pub fn has_query_slot(s: &str) -> bool {
    s.contains("%s") || s.contains("{query}")
}

/// 把一个 file:// 地址还原本地路径（%20 → 空格）。只处理 %XX，其余原样。
fn app_percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| -> Option<u8> {
                match c {
                    b'0'..=b'9' => Some(c - b'0'),
                    b'a'..=b'f' => Some(c - b'a' + 10),
                    b'A'..=b'F' => Some(c - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// 目标是本机程序时返回它的本地路径；网页 / 协议链接返回 None。
///
/// 认这三种写法：
///   · C:\Program Files\eudic\eudic.exe（含空格也行）
///   · \\server\share\app.exe（UNC）
///   · file:///C:/Program%20Files/eudic/eudic.exe
pub fn app_local_path(url: &str) -> Option<String> {
    let raw = url.trim().trim_matches('"').trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("file://") {
        let local = if rest.starts_with("//") {
            // file:////server/share → \\server\share
            format!("\\\\{}", rest.trim_start_matches('/').replace('/', "\\"))
        } else if rest.starts_with('/') {
            // file:///C:/x → C:\x
            rest.trim_start_matches('/').replace('/', "\\")
        } else if rest.as_bytes().get(1) == Some(&b':') {
            // file://C:/x（少见但合法）
            rest.replace('/', "\\")
        } else {
            // file://server/share → \\server\share
            format!("\\\\{}", rest.replace('/', "\\"))
        };
        let decoded = app_percent_decode(&local);
        return if decoded.trim().is_empty() { None } else { Some(decoded) };
    }
    let b = raw.as_bytes();
    let drive = b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic();
    if drive || raw.starts_with("\\\\") {
        Some(raw.to_string())
    } else {
        None
    }
}

/// 校验目标：本机程序查文件存在，网页 / 协议链接走 [validate_app_url]。
/// 返回本机路径（网页返回 None），供调用方决定用哪条启动链。
pub fn validate_app_target(url: &str) -> Result<Option<String>, String> {
    if let Some(p) = app_local_path(url) {
        if !std::path::Path::new(&p).exists() {
            return Err(format!("找不到这个程序：{p}"));
        }
        return Ok(Some(p));
    }
    validate_app_url(url)?;
    Ok(None)
}

/// 横条列表里代表「外部软件」的哨兵前缀：`@app:<id>`。
/// 和 `@fav:` 一样是保留名 —— 后面那段 id 由后端在 `apps` 里查。
/// 前端 `window.QS_APP_PREFIX` 必须与本常量保持一致。
pub const APP_PREFIX: &str = "@app:";

pub fn is_app_sentinel(name: &str) -> bool {
    name.starts_with(APP_PREFIX)
}

/// 由 app id 拼出横条哨兵
pub fn app_sentinel(id: &str) -> String {
    format!("{APP_PREFIX}{id}")
}

/// 直达入口在 `bar_list` 里的哨兵：`@go:<id>`。
pub fn shortcut_sentinel(id: &str) -> String {
    format!("{SHORTCUT_PREFIX}{id}")
}

/// 是不是直达入口的哨兵（`@go:<id>`）。
pub fn is_go_sentinel(n: &str) -> bool {
    n.starts_with(SHORTCUT_PREFIX)
}

/// 剪掉 `bar_list` 里指向**已经不存在**的直达入口的 `@go:<id>`，返回剪掉几个。
///
/// 和 `prune_app_sentinels` 同一职责：入口被删掉之后，横条上那一格必须跟着消失，
/// 否则会留一个点了没反应的死格子。
pub fn prune_shortcut_sentinels(cfg: &mut Config) -> usize {
    let alive: std::collections::HashSet<String> =
        cfg.shortcuts.iter().map(|x| shortcut_sentinel(&x.id)).collect();
    let before = cfg.bar_list.len();
    cfg.bar_list.retain(|n| !n.starts_with(SHORTCUT_PREFIX) || alive.contains(n));
    before - cfg.bar_list.len()
}

/// 剪掉 `bar_list` 里指向**已经不存在的外部软件**的 `@app:<id>` 哨兵。返回剪掉几个。
///
/// 和 [`prune_dangling_fav_sentinels`] 同一个病根：删 app 只动 `apps`，
/// `bar_list` 里那根哨兵谁也不管的话，设置页「横条上的引擎」会把
/// `@app:xxxx` 原文当引擎名显示出来（用户看到的就是"乱码"）。
pub fn prune_dangling_app_sentinels(cfg: &mut Config) -> usize {
    let ids: std::collections::HashSet<&str> =
        cfg.apps.iter().map(|a| a.id.as_str()).collect();
    let before = cfg.bar_list.len();
    cfg.bar_list
        .retain(|n| !is_app_sentinel(n) || ids.contains(&n[APP_PREFIX.len()..]));
    before - cfg.bar_list.len()
}

/// r89：剪掉 `bar_list` 里**找不到定义**的引擎名。返回剪掉的条数。
///
/// # 为什么需要（这条是给用户报的真 bug 收尾）
///
/// 用户报：「我之前把一个快捷键引擎加入到了横条，但是现在在引擎库里面我找不到
/// 那个引擎，但横条里有客观存在这个，我通过搜索方式也搜索不出来。」
///
/// 查下来是**`bar_list` 里留着一个没有定义的孤儿名字**：
/// `custom_engines` 里没有它、内置目录里也没有它，于是
///   · 引擎库（数据源是"目录 + custom_engines"）**看不到**它；
///   · 搜索也搜不到（搜的就是引擎库那份数据）；
///   · 横条那边按名字查不到定义，渲染成一颗点不动的幽灵图标。
///
/// 造成孤儿的最直接原因是"定义被覆盖/删除、但 `bar_list` 没跟着清"。
/// 正常路径（`remove_custom_engine`）是**会**清 `bar_list` 的，所以这次是
/// 一份被覆盖的配置留下的历史垃圾；而程序**没有任何机制**去发现并修复它，
/// 于是它就那么一直躺着，用户只看到"横条上有、引擎库里没有"。
///
/// 所以补这一道启动自检：凡是横条里既不是分隔线、也不是哨兵、又不在
/// 「内置引擎 + 自定义引擎」名单里的名字，一律剪掉。
///
/// ⚠ 只剪"**确定无定义**"的条目，判断口径必须和前端完全一致：
///   · 分隔线 `|`、OCR 哨兵 `@ocr`、识图哨兵 `@img`、外部软件哨兵
///     `@app:<id>` 都不是引擎名，跳过（前三个由别处校验，`@app:` 由
///     `prune_dangling_app_sentinels` 管）；
///   · 剩下的必须在 `engines::engines()`（内置）或 `custom_engines` 里找得到。
///   口径不一致的后果很严重：剪错了就等于**用户横条上的引擎无故消失**。
pub fn prune_undefined_bar_engines(cfg: &mut Config) -> usize {
    let builtin = crate::engines::engines();
    let custom: std::collections::HashSet<&str> =
        cfg.custom_engines.iter().map(|e| e.name.as_str()).collect();
    let before = cfg.bar_list.len();
    cfg.bar_list.retain(|n| {
        /* 分隔线与**所有**哨兵：不在这里判（各有各的归属校验）。
         *
         * ⚠ 这一串必须穷举干净 —— 漏一个就等于"用户横条上那格无故消失"。
         *   实测漏 `@fav:` 时，既有测试 `sanitize_prunes_dangling_sentinels`
         *   立刻变红（它构造了 `@fav:alive` 并期望它留着）。**这条测试救了我**：
         *   我第一版只排除了 `|` / `@ocr` / `@img` / `@app:` 四种。
         *
         * 现有哨兵全集（改这里时对着 config.rs 里的常量清单核一遍）：
         *   `|`        分隔线（SEP）
         *   `@ocr`     OCR 按钮
         *   `@img`     识图搜索按钮
         *   `@trans`   翻译按钮
         *   `@favquick` 收藏这段文字（v2.23.71 起是一等成员）
         *   `@qr`      二维码解析（v2.12.0）
         *   `@qrmake`  二维码生成（v2.12.2）
         *   `@any`     **万能框选**（v2.23.3：框完弹动作条让你挑）
         *   `@wrap`    包裹符号按钮
         *   `@txt:<op>` 文本处理（去空格 / 换行 / 标点 / 大小写…）
         *   `@app:<id>`  外部软件
         *   `@fav:<id>`  收藏夹
         *   `@go:<id>`   智能直达
         *
         * ⚠ v2.23.4：上面三行（`@qr` / `@qrmake` / `@any`）以前是漏的。
         *   这份清单自称"全集"，后来人照着它核对时很可能把 `@any` 从
         *   `is_bar_sentinel` 里删掉 —— 那正好会造成这条注释在防的事故
         *   （用户横条上的万能框选读一次配置就消失）。
         */
        if is_bar_sentinel(n) {
            return true;
        }
        // 空白名没意义，剪掉
        if n.trim().is_empty() {
            return false;
        }
        builtin.contains_key(n.as_str()) || custom.contains(n.as_str())
    });
    before - cfg.bar_list.len()
}

/* ---------------- 网格页（多页） ---------------- */

/// 简单的 `*` 通配匹配（不区分大小写）。只支持 `*`，够用了：
/// 用户填 `chrome.exe`（精确）或 `*chrome*`（模糊），不需要完整 glob。
fn grid_glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// 一条「应用模式」对一个进程名的匹配得分；不匹配返回 None。
///
/// 得分 = (具体度, 模式长度)：`2` = 精确匹配（无 `*`），`1` = 通配匹配。
/// 排序口径（横条与网格页**共用**，保证两类组件"冲突怎么办"完全一致）：
///   1. 精确 > 通配；
///   2. 同为通配时模式更长（更具体）的优先；
///   3. 完全并列时先配的优先（由调用方的 `>` 比较天然做到）。
///
/// 大小写不敏感：Windows 进程名不分大小写，`Chrome.exe` 与 `chrome.exe`
/// 必须算同一个，否则用户从任务管理器抄下来的名字永远对不上。
fn app_match_score(pat: &str, app: &str) -> Option<(u8, usize)> {
    let pat = pat.trim();
    if pat.is_empty() || app.trim().is_empty() {
        return None;
    }
    if pat.contains('*') {
        if grid_glob_match(pat, app.trim()) {
            Some((1, pat.chars().count()))
        } else {
            None
        }
    } else if pat.eq_ignore_ascii_case(app.trim()) {
        Some((2, pat.chars().count()))
    } else {
        None
    }
}

/// 按 id 找页下标。
pub fn grid_page_index(cfg: &Config, id: &str) -> Option<usize> {
    cfg.grid_pages.iter().position(|p| p.id == id)
}

/// 横条专项里，这个应用命中的是第几条（下标）。
pub fn pick_bar_app_index(cfg: &Config, app: &str) -> Option<usize> {
    let mut best: Option<((u8, usize), usize)> = None;
    for (i, b) in cfg.bar_app_items.iter().enumerate() {
        let Some(score) = app_match_score(&b.app, app) else { continue };
        let better = match best {
            None => true,
            Some((s, _)) => score.0 > s.0 || (score.0 == s.0 && score.1 > s.1),
        };
        if better {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

/// 网格页绑定里，这个应用命中的是第几条（下标）。
pub fn pick_grid_app_index(cfg: &Config, app: &str) -> Option<usize> {
    let mut best: Option<((u8, usize), usize)> = None;
    for (i, b) in cfg.grid_app_pages.iter().enumerate() {
        let Some(score) = app_match_score(&b.app, app) else { continue };
        let better = match best {
            None => true,
            Some((s, _)) => score.0 > s.0 || (score.0 == s.0 && score.1 > s.1),
        };
        if better {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

/// 「这一格到底是不是横条/网格页里合法的一格」—— 和 `prune_undefined_bar_engines`
/// 的剥离口径**完全一致**（同一条判定，两处调用，不会各说各话）。
///
/// 合法 = 分隔线 / 内置哨兵 / 外部软件 / 收藏夹 / 智能直达 / 内置引擎 / 自定义引擎。
pub fn bar_member_defined(cfg: &Config, n: &str) -> bool {
    if is_bar_sentinel(n) {
        return true;
    }
    if n.trim().is_empty() {
        return false;
    }
    crate::engines::engines().contains_key(n)
        || cfg.custom_engines.iter().any(|e| e.name == n)
}

/// 新建"引擎 / 外部软件"时**不能用的名字**：这些是横条上的功能哨兵。
///
/// 为什么必须挡（v2.23.4 从只挡 `@ocr` 扩成整张表）：
/// 渲染时哨兵分支先命中，所以用户建一个叫 `@any` 的引擎，保存是成功的、
/// 界面上却永远是那颗「万能框选」—— 他自己那条永远点不出来，设置里那行
/// 也显示成「万能框选」，没人看得出原因。`@ocr` 当年就是这么被挡的，
/// 后来新增的几个哨兵一直没跟上。
///
/// 返回一句"这是谁的标记"，给调用方拼错误文案。
pub fn reserved_sentinel_name(name: &str) -> Option<&'static str> {
    match name.trim() {
        BAR_OCR => Some("横条上「文字识别」按钮的标记"),
        BAR_IMG => Some("横条上「识图搜索」按钮的标记"),
        BAR_TRANS => Some("横条上「翻译」按钮的标记"),
        BAR_ANY => Some("横条上「万能框选」按钮的标记"),
        BAR_QR => Some("横条上「二维码解析」按钮的标记"),
        BAR_QRMAKE => Some("横条上「二维码生成」按钮的标记"),
        BAR_WRAP => Some("横条上「包裹符号」按钮的标记"),
        BAR_FAVQUICK => Some("横条上「收藏这段文字」按钮的标记"),
        _ => None,
    }
}

/// 横条/网格页里的「哨兵」：不是引擎名，但确实是合法的一格。
fn is_bar_sentinel(n: &str) -> bool {
    n == SEP
        || n == BAR_OCR
        || n == BAR_IMG
        || n == BAR_TRANS
        || n == BAR_ANY
        || n == BAR_WRAP
        || n == BAR_QR
        || n == BAR_QRMAKE
        /* v2.23.75：`@favquick` 是 v2.23.71 起的一等成员，但漏进了白名单。
         * 后果是启动时被 `prune_undefined_bar_engines` 当孤儿剪掉，然后
         * `load()` 的迁移又因 `fav_quick_show=true` 把它补回来 —— 用户
         * 「移出横条」永远不生效，顺序也每次被重置。 */
        || n == BAR_FAVQUICK
        || is_wrap_sentinel(n)
        || is_text_sentinel(n)
        || is_model_sentinel(n)
        || is_app_sentinel(n)
        || is_fav_sentinel(n)
        || is_go_sentinel(n)
}

// 这个应用该用哪一页（返回 `grid_pages` 的下标）。
// # 优先级（用户问的"冲突怎么办"）
//
// 1. **精确匹配**优先于通配匹配（`chrome.exe` 比 `*chrome*` 更具体）；
// 2. 同为通配时，**模式越长越优先**（`*chrome.exe` 比 `*chrome*` 具体）；
// 3. 完全并列时，**配置表里靠前的赢**（先配的说了算，行为可预测）；
// 4. 都没命中 / 命中的页已被删 → 回落到 `grid_default_page`，再不行用第一页。
/* 这里原本还有一个 `pick_grid_page(cfg, app)`：只算"绑到哪一页"，不做
 * 「专项页为空 → 回退默认页」那层展示规则。它已经被 `resolve_grid_page`
 * 完全覆盖（后者把两件事分开做，还多返回 note 给设置页看），而且**一个调用点
 * 都没有** —— 两个函数算同一件事是隐患（改了一个忘另一个），直接删掉。 */

/// 单项显示样式的合法值（`icon` 只图标 / `text` 只名称 / `both` 图标+名称）。
/// 不合法的一律当"没设置"——这类值只可能来自手改配置或旧备份，
/// 与其猜用户想干什么，不如老老实实回落到网格级默认。
pub fn grid_item_style_valid(v: &str) -> Option<&'static str> {
    match v.trim() {
        "icon" => Some("icon"),
        "text" => Some("text"),
        "both" => Some("both"),
        _ => None,
    }
}

/// 网格页归一：老配置补页、修 id/名字、清悬空绑定、同步 `grid_list` 镜像。
///
/// 返回改动条数（只用于日志）。
pub fn normalize_grid_pages(c: &mut Config) -> usize {
    let mut changed = 0usize;

    /* ① 老配置（只有 grid_list）→ 补出一页「默认」。
     *    用户升级后第一次打开网格页看到的还是原来那些格子，不会突然清空。 */
    if c.grid_pages.is_empty() {
        c.grid_pages.push(GridPage {
            id: "p1".to_string(),
            name: "默认".to_string(),
            items: c.grid_list.clone(),
        });
        c.grid_default_page = "p1".to_string();
        changed += 1;
    }

    /* ② id 去重 / 补空；名字补空 */
    let mut seen: Vec<String> = Vec::new();
    let mut next_no = 1usize;
    for p in c.grid_pages.iter_mut() {
        if p.id.trim().is_empty() || seen.contains(&p.id) {
            loop {
                let cand = format!("p{next_no}");
                next_no += 1;
                if !seen.contains(&cand) {
                    p.id = cand;
                    break;
                }
            }
            changed += 1;
        }
        seen.push(p.id.clone());
        if p.name.trim().is_empty() {
            p.name = format!("网格页 {}", seen.len());
            changed += 1;
        }
        // 形状净化：空名/重复项丢掉（和 set_grid_items 同一口径）
        let mut out: Vec<String> = Vec::new();
        for it in p.items.iter() {
            let n = it.trim().to_string();
            if n.is_empty() || out.contains(&n) || out.len() >= 60 {
                changed += 1;
                continue;
            }
            out.push(n);
        }
        if out.len() != p.items.len() {
            p.items = out;
        }
    }

    /* ③ 默认页必须存在 */
    if grid_page_index(c, &c.grid_default_page).is_none() {
        c.grid_default_page = c.grid_pages.first().map(|p| p.id.clone()).unwrap_or_default();
        changed += 1;
    }

    /* ④ 应用绑定：空名 / 指向已删页 / 重复绑定 都清掉（先配的保留） */
    let before = c.grid_app_pages.len();
    let mut kept: Vec<GridAppPage> = Vec::new();
    for b in c.grid_app_pages.iter() {
        let app = b.app.trim().to_string();
        if app.is_empty() || grid_page_index(c, &b.page).is_none() {
            continue;
        }
        if kept.iter().any(|x| x.app.eq_ignore_ascii_case(&app)) {
            continue;
        }
        kept.push(GridAppPage { app, page: b.page.clone() });
    }
    if kept.len() != before {
        changed += before - kept.len();
        c.grid_app_pages = kept;
    }

    /* ⑤ 兼容镜像：`grid_list` 始终等于默认页的内容。
     *    还有一批老代码/导出分组只认 `grid_list`，让它别指向一份过期的内容。 */
    let mirror = grid_page_index(c, &c.grid_default_page)
        .and_then(|i| c.grid_pages.get(i))
        .map(|p| p.items.clone())
        .unwrap_or_default();
    if c.grid_list != mirror {
        c.grid_list = mirror;
        changed += 1;
    }

    /* ⑥ 单项显示样式：只留合法值 + 去掉空键。
     *    键是格子里存的名字，用户把那一项删掉之后这里会留一条"孤儿"，
     *    但**故意不清** —— 删了再加回来时样式还在，比"又要重设一遍"友好。 */
    let before_style = c.grid_item_style.len();
    let valid: std::collections::BTreeMap<String, String> = c
        .grid_item_style
        .iter()
        .filter_map(|(k, v)| {
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            grid_item_style_valid(v).map(|s| (key.to_string(), s.to_string()))
        })
        .collect();
    if valid.len() != before_style {
        changed += before_style - valid.len();
        c.grid_item_style = valid;
    }

    changed
}

/* ---------------- 按应用绑定：解析（横条 / 网格页共用一套规则） ---------------- */

/// 一次「按应用解析」的结果。
///
/// 横条和网格页都返回它 —— 设置页照着 `source` / `note` 就能说清
/// 「现在是专项还是默认、为什么回退」，不需要再各自实现一遍判定。
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// 最终要显示的内容（引擎名 / 哨兵名）。
    pub items: Vec<String>,
    /// `"app"` = 命中了某个应用的专项配置；`"default"` = 回落到默认配置。
    pub source: &'static str,
    /// 命中的绑定（进程名模式，可能含 `*`）；没命中是空串。
    pub matched: String,
    /// 回退 / 修正的原因（给设置页与日志看）；没发生就是空串。
    pub note: String,
}

/* `Resolved::is_default()` 删掉了：调用方判断"是不是回退"一律直接看
 * `source == "default"`（`note` 里还有更具体的原因），这个 getter 从加上那天起
 * 就没有一个使用者——留着只会让人以为它在别处被依赖。 */

/// 网格页解析结果：在 `Resolved` 之上多带"实际显示的是哪一页"。
#[derive(Clone, Debug, Default)]
pub struct ResolvedGridPage {
    /// `grid_pages` 里的下标。
    pub index: usize,
    pub id: String,
    pub name: String,
    pub resolved: Resolved,
}

/// 把「这一格还能不能显示」的条目数出来（不修改内容）。
fn usable_count(cfg: &Config, items: &[String]) -> usize {
    items.iter().filter(|n| bar_member_defined(cfg, n)).count()
}

/// **横条**：这个应用该看到哪一份内容。
///
/// 判定顺序（和网格页完全对称，见 `resolve_grid_page`）：
/// 1. 进程名为空 → 默认横条（取不到进程名时绝不误绑）；
/// 2. 没有命中的绑定 → 默认横条；
/// 3. 命中但内容为空 → 默认横条，`note` 说明"专项配置为空"；
/// 4. 命中但内容里没有一格是可用的（引擎被删/哨兵失效）→ 默认横条，
///    `note` 说明"专项配置里的内容都不可用"；
/// 5. 否则**严格按专项配置**显示。
///
/// ⚠ 第 3、4 条是用户明确要求的"清空/缺失/校验失败一律回退默认"。
///   它们和"没配过"在界面上**结果一致**（都是默认横条），区别只在 `note`
///   里给一句原因，方便设置页解释。
pub fn resolve_bar(cfg: &Config, app: &str) -> Resolved {
    let default = || Resolved {
        items: cfg.bar_list.clone(),
        source: "default",
        matched: String::new(),
        note: String::new(),
    };
    let app = app.trim();
    if app.is_empty() {
        return default();
    }
    let Some(i) = pick_bar_app_index(cfg, app) else {
        return default();
    };
    let b = &cfg.bar_app_items[i];
    let pattern = b.app.trim().to_string();
    if b.items.is_empty() {
        return Resolved {
            items: cfg.bar_list.clone(),
            source: "default",
            matched: pattern,
            note: "专项配置为空".to_string(),
        };
    }
    if usable_count(cfg, &b.items) == 0 {
        return Resolved {
            items: cfg.bar_list.clone(),
            source: "default",
            matched: pattern,
            note: "专项配置里的内容都不可用".to_string(),
        };
    }
    Resolved {
        items: b.items.clone(),
        source: "app",
        matched: pattern,
        note: String::new(),
    }
}

/// **网格页**：这个应用该看到哪一页。
///
/// 和 `resolve_bar` 同一套顺序，只是"内容"落在页上：
/// 1. 进程名为空 / 没命中绑定 → 默认页；
/// 2. 命中的绑定指向一页**已经不存在**的页 → 默认页（`normalize_grid_pages`
///    按理已经剪掉了，这里再兜一层，防"配置读到一半被删"）；
/// 3. 命中的页内容为空 → 默认页，`note` = "专项页为空"；
/// 4. 命中的页里没有一格可用 → 默认页，`note` = "专项页里的内容都不可用"；
/// 5. 否则**严格按专项页**显示。
///
/// ⚠ 回退时返回的是**默认页的下标**，不是"钉在空页上再塞默认内容" ——
///   这样翻页器的页名/页码、编辑时的"当前页"、切页后记下的"应用→页"全都指向
///   同一页，不会出现"显示的是默认内容、绑的却是另一页"这种前后不一致。
pub fn resolve_grid_page(cfg: &Config, app: &str) -> ResolvedGridPage {
    let def_idx = grid_page_index(cfg, &cfg.grid_default_page).unwrap_or(0);
    let at = |idx: usize| -> (String, String, Vec<String>) {
        match cfg.grid_pages.get(idx) {
            Some(p) => (p.id.clone(), p.name.clone(), p.items.clone()),
            None => (String::new(), "默认".to_string(), cfg.grid_list.clone()),
        }
    };
    let fallback = |note: &str, matched: &str| -> ResolvedGridPage {
        let (id, name, items) = at(def_idx);
        ResolvedGridPage {
            index: def_idx,
            id,
            name,
            resolved: Resolved {
                items,
                source: "default",
                matched: matched.to_string(),
                note: note.to_string(),
            },
        }
    };
    let app = app.trim();
    if app.is_empty() {
        return fallback("", "");
    }
    let Some(bi) = pick_grid_app_index(cfg, app) else {
        return fallback("", "");
    };
    let b = &cfg.grid_app_pages[bi];
    let pattern = b.app.trim().to_string();
    let Some(pi) = grid_page_index(cfg, &b.page) else {
        return fallback("绑定的页不存在", &pattern);
    };
    // 绑的就是默认页：内容本来就一样，直接算"按专项"（页名/页码保持默认页）
    if pi == def_idx {
        let (id, name, items) = at(pi);
        return ResolvedGridPage {
            index: pi,
            id,
            name,
            resolved: Resolved { items, source: "app", matched: pattern, note: String::new() },
        };
    }
    let (id, name, items) = at(pi);
    if items.is_empty() {
        return fallback("专项页为空", &pattern);
    }
    if usable_count(cfg, &items) == 0 {
        return fallback("专项页里的内容都不可用", &pattern);
    }
    ResolvedGridPage {
        index: pi,
        id,
        name,
        resolved: Resolved { items, source: "app", matched: pattern, note: String::new() },
    }
}

/// 横条专项配置的归一：trim、去重、剪掉找不到定义的孤儿、清空整条绑定。
///
/// 为什么"清空就整条丢掉"：用户要求"专项配置被清空时回退默认"，
/// 而一条 `items: []` 的绑定和"没有绑定"在展示上完全等价 —— 留着它只会在
/// 设置页里显示一条"已绑定但空"的幽灵记录。丢掉之后 `matched` 也自然为空，
/// 一句话就能说清"这个应用没配过，用默认"。
pub fn normalize_bar_app_items(c: &mut Config) -> usize {
    let mut changed = 0usize;
    let mut kept: Vec<BarAppItems> = Vec::new();
    for b in c.bar_app_items.iter() {
        let app = b.app.trim().to_string();
        if app.is_empty() {
            changed += 1;
            continue;
        }
        if kept.iter().any(|x| x.app.eq_ignore_ascii_case(&app)) {
            changed += 1;
            continue;
        }
        let mut items: Vec<String> = Vec::new();
        for raw in b.items.iter() {
            let n = raw.trim().to_string();
            if n.is_empty() || !bar_member_defined(c, &n) || items.contains(&n) {
                changed += 1;
                continue;
            }
            items.push(n);
        }
        if items.len() > 60 {
            items.truncate(60);
            changed += 1;
        }
        if items.is_empty() {
            // 剪干净了 = 这份专项等于没有 → 整条丢掉（展示上回退默认横条）
            changed += 1;
            continue;
        }
        if items != b.items || app != b.app {
            changed += 1;
        }
        kept.push(BarAppItems { app, items });
    }
    if kept.len() != c.bar_app_items.len() {
        changed += 1;
    }
    c.bar_app_items = kept;
    changed
}

/// 一条自定义引擎"能不能真的用起来"。
///
/// 判据和前端 `qsMergeCustomEngines` **逐条同源**（那边是 `kind === 'hotkey' &&
/// !hotkey → continue` / `kind !== 'hotkey' && !url → continue`）：
///   · 快捷键类：要有一串按键（`hotkey`），地址本来就没意义；
///   · 搜索 / 打开类：要有地址（搜索类还要求带 `%s`，那是写入时校验的，这里只管空）。
///
/// ⚠ 两边口径必须一致，否则就会出现用户报的那个 bug：后端认为"这条引擎是好的"
///   （所以 `toggle_bar_engine` 放行、设置页显示「已在横条」），而前端合并目录时
///   按同一份数据把它当成"没定义"跳过 —— 横条渲染时按名字查不到，那一格就
///   **画不出来**。用户看到的正是「设置里明明在横条上，横条里却没有」。
pub fn custom_engine_usable(e: &CustomEngine) -> bool {
    match e.kind {
        EngineKind::Hotkey => !e.hotkey.trim().is_empty(),
        _ => !e.url.trim().is_empty(),
    }
}

/// 修「空壳」自定义引擎。返回救回来的条数。
///
/// # 为什么需要（用户报的 bug，2026-10-22）
///
/// 「我把两个快捷键引擎固定到了横条里面，但横条里实际没显示，设置里又看到
///   它们被放在了横条上。」
///
/// 现场：配置里那两条是 `{name:"微信截图", url:"", kind:"search", hotkey:""}` ——
/// 既是搜索类（要求地址）又没地址、也没有按键序列，什么都干不了。查本地备份
/// 可以确认它们是**被一份缺字段的云端备份覆盖**成这样的（12:18 的备份里还是
/// `kind:"hotkey", hotkey:"alt+a", app_path:"D:\software\Weixin\Weixin.exe"`，
/// 13:56 那次「云端备份较新，已恢复到本机」之后就全空了）。
/// 根因那半边在 `apply_view`（已修）；这里只做**补救**。
///
/// 处理：有按键序列、只是种类丢了 → 认回快捷键类（救回来）。
///
/// ⚠ 真·空壳（什么都没有）这里**不删、也不从横条上摘**。用户原话：
///   「你不能把它给删掉啊！没显示是很严重的问题」—— 定义是他起的名字、
///   上面还挂着他换过的图标，摘掉等于把他做的东西藏起来。
///   横条那边改成：画一颗带「!」的格子，点一下提示「去设置里补上」
///   （bar.js 的 `barList()` / `renderBar`），设置页那一行标红。
///   这样"设置说在横条上"和"横条里看得见"两句话重新对得上。
/// 这个组合键能不能当「唤起网格页」的快捷键。
///
/// 目前只拦一条：**Ctrl+C**。它是系统复制，而网格页是"按一下就盖住半个屏幕"的
/// 浮层 —— 让唤出键落在复制上，等于把复制废掉（用户报的"干扰正常复制"）。
/// 其它组合交给 `parse_hotkey` 的语法校验和收藏夹冲突检查。
///
/// ⚠ 这是**唯一判据**，读配置（`migrate_legacy_grid_hotkey`）、设置页保存
/// （`set_grid_hotkey`）、备份导入（`apply_view` 的网格段）三处都调它，
/// 免得"从备份恢复进来的 ctrl+c 又被写回去"。
pub fn grid_hotkey_allowed(combo: &str) -> bool {
    !combo.trim().eq_ignore_ascii_case("ctrl+c")
}

/// 老配置里的 `grid_hotkey: "ctrl+c"` 换成新默认值。
///
/// 为什么必须迁移而不是"读的时候不认就行"：设置页会把配置里的值显示成
/// 用户当前的选择。留着 ctrl+c 却让它不生效（钩子里拦掉），用户看到的
/// 就是"我明明把快捷键设成 Ctrl+C 了，怎么按都没反应" —— 比不弹还难查。
///
/// 返回是否改过（调用方拿它决定要不要写回磁盘 / 记日志）。
pub fn migrate_legacy_grid_hotkey(cfg: &mut Config) -> bool {
    if grid_hotkey_allowed(&cfg.grid_hotkey) {
        return false;
    }
    let old = cfg.grid_hotkey.clone();
    cfg.grid_hotkey = default_grid_hotkey();
    crate::win::log(&format!(
        "config: 网格快捷键 {old} 是系统复制，已换成 {}（Ctrl+C 恢复为纯复制）",
        cfg.grid_hotkey
    ));
    true
}

pub fn repair_dead_custom_engines(cfg: &mut Config) -> usize {
    let mut fixed = 0usize;
    for e in cfg.custom_engines.iter_mut() {
        if custom_engine_usable(e) {
            continue;
        }
        /* 名字上挂着「手工改写的地址」（url_overrides）也算能用 —— `engine_entry`
         * 的优先级是 url_overrides > custom_engines，它真能打开 / 能搜。 */
        if cfg.url_overrides.contains_key(&e.name) {
            continue;
        }
        // 有按键序列 → 它本来就是快捷键类，只是种类丢了（缺字段的备份常见）
        if e.kind != EngineKind::Hotkey && !e.hotkey.trim().is_empty() {
            e.kind = EngineKind::Hotkey;
            e.url = String::new();
            fixed += 1;
            continue;
        }
        crate::win::log(&format!(
            "config: 自定义引擎「{}」既没地址也没按键序列（可能是缺字段的备份覆盖过），横条上会显示成待补全的格子",
            e.name
        ));
    }
    fixed
}

/// r72：把识图按钮并进 `bar_list`（`@img` 哨兵）。返回是否改动过。
/// 以前识图是横条上一个**位置固定**的按钮（`#btnImg`），不在 bar_list 里，
/// 所以设置页那一行只能写「位置固定」：不能上下移、不能拖、也没有「移出」。
/// 用户原话：「识图搜索加入了横条之后，在引擎横条上的引擎这个框架里面，它只有
/// 一个换图标的按钮，应该也要有一个编辑图标，恢复默认图标，移出的按钮，也能
/// 通过按钮来进行引擎位置的移动，以及通过按住来移动位置。」
///
/// 要这五件事都成立，它就必须和普通引擎一样是 bar_list 的成员 —— 排序、拖拽、
/// 移除全是按这张表走的。老配置里没有这根哨兵，所以启动时补一根（追加到末尾，
/// 和它原来在横条上的位置基本一致）；«关掉识图» 或 «不加到横条» 的配置不补。
pub fn ensure_img_bar_sentinel(cfg: &mut Config) -> bool {
    if !cfg.img_enable || !cfg.img_add_to_bar {
        return false;
    }
    if cfg.bar_list.iter().any(|n| n == BAR_IMG) {
        return false;
    }
    cfg.bar_list.push(BAR_IMG.to_string());
    true
}

/// v1.5.16：把翻译按钮并进 `bar_list`（`@trans` 哨兵）。
///
/// 和 `ensure_img_bar_sentinel` 同一套道理：翻译按钮要能拖位置、能换图标、
/// 能移出，就必须是 bar_list 的一员。老配置里没有这根哨兵，启动时补一根
/// （追加到末尾）；「翻译」总开关关着时不补 —— 用户主动关掉的功能，
/// 不该在升级时又把按钮塞回横条。
///
/// ⚠ v2.23.80：还必须看 `trans_add_to_bar`。以前只看总开关，于是用户在设置里
///   点「移出」之后，**每次启动都被补回来**（用户报的「重启又出现在横条上」）。
///   移出时 `toggle_bar_engine_impl` 会把这一位记成 false，这里就不补了；
///   用户再点「加进横条」时又记回 true。
pub fn ensure_trans_bar_sentinel(cfg: &mut Config) -> bool {
    if !cfg.trans_enable || !cfg.trans_add_to_bar {
        return false;
    }
    if cfg.bar_list.iter().any(|n| n == BAR_TRANS) {
        return false;
    }
    cfg.bar_list.push(BAR_TRANS.to_string());
    true
}

/// v2.23.80：**一次性**把「用户以前就移出过翻译」这件事补进配置。
///
/// 什么时候需要：升级到本版本之前，`trans_add_to_bar` 这个键根本不存在，
/// 而旧代码每次启动都会把 `@trans` 补回横条。所以只凭 serde 默认值（true）
/// 无法区分两种人：
///   · 从 v1.5.16 之前一路用上来、横条上一直没有翻译按钮的老配置；
///   · **主动把翻译移出过**的配置（用户报的就是这个）。
/// 两种人在本版本里的期望其实一样：**别再自动替我加**。
/// 设置页「把翻译加进横条」那颗按钮一直都在，想加回来随时能点。
///
/// 返回 true 表示改过配置（调用方负责落盘）。
pub fn infer_trans_bar_preference(cfg: &mut Config) -> bool {
    if cfg.trans_bar_migrated {
        return false;
    }
    cfg.trans_bar_migrated = true;
    if !cfg.bar_list.iter().any(|n| n == BAR_TRANS) {
        cfg.trans_add_to_bar = false;
    }
    true
}

/// 一次翻译参与的引擎（口径同 main.rs 的 `ocr_engine_plan`）：
/// 默认引擎 + 「同时翻译」名单，按**注册表顺序**排（翻译窗里几家文本框的
/// 左右顺序由此决定，稳定才找得到自己要看的那家），并去重。
///
/// `sanitize` 已经保证过两份名单都合法，这里仍然逐个 `find` 兜底 ——
/// 命令路径（`trans_run` 等）拿到的配置可能来自还没 sanitize 的快照。
pub fn trans_plan(c: &Config) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let def = c.trans_engine.trim();
    if crate::trans_engines::find(def).is_some() {
        out.push(def.to_string());
    }
    for e in crate::trans_engines::ENGINES {
        if e.id == def {
            continue;
        }
        if c.trans_multi.iter().any(|x| x == e.id) && !out.iter().any(|x| x == e.id) {
            out.push(e.id.to_string());
        }
    }
    out
}

/// 某家翻译引擎的凭据（用户填的那部分）。
///
/// 模型 / base 的**缺省值不在这里补** —— 那是注册表的事，读的人统一走
/// `trans_engines::Creds::model_for / base_for`（和 OCR 的 `ocr_creds`
/// 一个路子：填了用填的，没填用注册表预置的）。
pub fn trans_creds(c: &Config, id: &str) -> crate::trans_engines::Creds {
    let g = |m: &HashMap<String, String>| m.get(id).cloned().unwrap_or_default();
    crate::trans_engines::Creds {
        key: g(&c.trans_keys),
        secret: g(&c.trans_secrets),
        base: g(&c.trans_bases),
        model: g(&c.trans_models),
    }
}

/// 外部软件地址里**不允许出现**的协议。
///
/// 这些要么是脚本/数据载体（javascript:、data:、vbscript:），要么是
/// 浏览器内部页面（about:、chrome:、res:），要么是 Windows 上出了名的
/// 漏洞载体（ms-msdt:、search-ms:、mhtml:）。它们对「打开一个软件」没有任何
/// 正当用途，拦住比留着安全。
const APP_URL_BLOCKED_SCHEMES: &[&str] = &[
    "javascript", "vbscript", "data", "blob", "about", "chrome", "edge",
    "res", "mhtml", "ms-msdt", "search-ms",
];

/// 地址长度上限。再长的地址不可能是人手填的，只可能是误粘贴。
pub const APP_URL_MAX: usize = 2048;

/// 启动参数长度上限。正常命令行远到不了；拦住误粘贴的整段文本。
pub const APP_ARGS_MAX: usize = 1024;

/// 只校验**地址**本身（打开前也要走一遍，见 main.rs 的 open_app）。
/// 错误信息都是直接给用户看的中文。
pub fn validate_app_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("地址不能为空".into());
    }
    if url.chars().count() > APP_URL_MAX {
        return Err("地址太长了，检查一下是不是贴错了".into());
    }
    if url.chars().any(|c| c.is_whitespace()) {
        return Err("地址里不能有空格（空格请写成 %20）".into());
    }
    // 取协议名：第一个冒号之前那一段。没有冒号 = 用户填的是
    // 「www.example.com」这种不带协议的形式 —— 不猜，直接要求补全。
    let Some(colon) = url.find(':') else {
        return Err("地址要带协议，例如：\nhttps://example.com\nweixin://\nfile:///C:/App/app.exe".into());
    };
    let scheme = &url[..colon];
    if scheme.is_empty()
        || !scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err("协议名不对：地址要以「字母://」开头，例如 https://".into());
    }
    let lower = scheme.to_ascii_lowercase();
    if APP_URL_BLOCKED_SCHEMES.contains(&lower.as_str()) {
        return Err(format!("「{lower}:」这种地址打不开软件，已拦住"));
    }
    // http/https 至少得有个主机名，光一个 https:// 没有意义
    if lower == "http" || lower == "https" {
        let rest = &url[colon + 1..];
        let host = rest.strip_prefix("//").unwrap_or("");
        if host.trim_matches('/').is_empty() {
            return Err("http(s) 地址后面要跟上网址，例如 https://example.com".into());
        }
    }
    Ok(())
}

/// 校验并产出一条外部软件记录。错误信息都是直接给用户看的中文。
///
/// `skip_id` = 编辑时正在改的那条的 id（重名检查要跳过自己）。
/// 新建时传 None，`id` 由调用方用 [`new_app_id`] 现生成一个。
///
/// `kind`（#135）= `"search"` / `"open"`，空串按 url 有没有 `%s` 现推
/// （容忍没带类型的老调用方）。类型与地址必须自洽，契约和网页引擎三类型
/// 完全一致：搜索类的 `%s` 代表选中的文字，打开类原样打开、带了 `%s`
/// 反而打不开。
///
/// v3.0.3：生产路径全走 [`clean_app_full`]（要收 args / admin），
/// 这个包装**只剩单测在用** —— 标 `#[cfg(test)]`，理由同 [`app_kind`]。
#[cfg(test)]
pub fn clean_app(
    cfg: &Config,
    name: &str,
    url: &str,
    kind: &str,
    skip_id: Option<&str>,
) -> Result<ExternalApp, String> {
    clean_app_full(cfg, name, url, kind, "", false, skip_id)
}

/// 完整版：额外接受**启动参数**与**管理员身份**（仅本机程序可用）。
///
/// 本机程序的判定见 [app_local_path]：只要目标是本机 exe / lnk，就允许
/// 带空格的原生路径，并且 args 里可以用 %s / {query} 标出搜索词位置。
/// 网页与协议链接保持老契约：args 必须空、admin 必须 false。
///
/// 类型与目标的契约：
///   · 本机 + 搜索：args 必须带 %s 或 {query}（搜索词会替换进去）
///   · 本机 + 打开：args 原样传，禁带占位符
///   · 网页 + 搜索：url 必须带 %s（老口径不变）
///   · 网页 + 打开：url 禁带 %s
pub fn clean_app_full(
    cfg: &Config,
    name: &str,
    url: &str,
    kind: &str,
    args: &str,
    admin: bool,
    skip_id: Option<&str>,
) -> Result<ExternalApp, String> {
    let name = name.trim();
    let url = url.trim();
    let args = args.trim();

    if args.chars().count() > APP_ARGS_MAX {
        return Err("启动参数太长了，检查一下是不是贴错了".into());
    }

    let kind = match kind {
        "search" => "search",
        "open" => "open",
        "" => {
            if url.contains("%s") || has_query_slot(args) {
                "search"
            } else {
                "open"
            }
        }
        _ => return Err("类型只能选「搜索」或「打开」".into()),
    };

    if name.is_empty() {
        return Err("名字不能为空".into());
    }
    if name.chars().count() > 24 {
        return Err("名字太长了，控制在 24 个字以内".into());
    }
    if name.contains(SEP) {
        return Err("名字里不能有竖线「|」，它被用作分隔线的标记".into());
    }
    if let Some(who) = reserved_sentinel_name(name) {
        return Err(format!("名字不能是「{name}」，它是{who}"));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("名字里不能有换行之类的控制字符".into());
    }
    for a in cfg.apps.iter() {
        if Some(a.id.as_str()) == skip_id {
            continue;
        }
        if a.name == name {
            return Err(format!("已经有一个叫「{name}」的外部软件了"));
        }
    }

    // 参数 / 管理员只对本机程序有意义。先判本机，能给出比地址校验更
    // 贴题的报错（网页地址 + 参数是最常见的误填）。
    let is_local = app_local_path(url).is_some();
    if !is_local && (!args.is_empty() || admin) {
        return Err("启动参数 / 管理员身份只能配本机程序（地址填 C:/… 或 file:///C:/…）".into());
    }

    let local_path = validate_app_target(url)?;

    if local_path.is_some() {
        if kind == "search" && !has_query_slot(args) {
            return Err("本机程序搜索类要在启动参数里用 %s 或 {query} 标出搜索词的位置，例如：-w {query}".into());
        }
        if kind == "open" && has_query_slot(args) {
            return Err("打开类的启动参数里不能有 %s / {query} —— 它是原样启动的".into());
        }
    } else {
        // 网页契约不变：搜索类必须带 %s，打开类禁带。
        if kind == "search" && !url.contains("%s") {
            return Err("搜索类地址里必须带 %s（它代表选中的文字）".into());
        }
        if kind == "open" && url.contains("%s") {
            return Err("打开类地址里不能有 %s —— 它是原样打开的，带了会打不开".into());
        }
    }

    // 本机路径原样存（保留用户填的写法），启动时再由 app_local_path 还原。
    let stored_url = if local_path.is_some() {
        url.trim_matches('"').trim().to_string()
    } else {
        url.to_string()
    };

    Ok(ExternalApp {
        id: String::new(),
        name: name.to_string(),
        url: stored_url,
        kind: kind.to_string(),
        args: args.to_string(),
        admin,
    })
}

/* ================================================================== */
/* 内置软件引擎（v2.23.129）                                          */
/* ================================================================== */

/// 内置「欧路词典」软件引擎的固定 id —— 横条哨兵就是 @app:eudic。
///
/// 固定 id 是刻意的：图标覆盖存在 overrides["@app:eudic"] 里，
/// 用户改路径、重选 exe 之后，那颗图标仍然挂得住。
pub const EUDIC_APP_ID: &str = "eudic";
/// 欧路词典默认安装位置（绝大多数机器就是这里）。
pub const EUDIC_EXE_DEFAULT: &str = r"C:\Program Files\eudic\eudic.exe";
/// 内置欧路词典的启动参数：-w <词> 是它的命令行查词开关。
pub const EUDIC_ARGS: &str = "-w {query}";

/// 欧路词典装在哪：先看几个常规目录，再问注册表 App Paths。
///
/// 真实场景就是「装在 D 盘 / 便携版」—— 光凭默认路径猜不到，所以有第二层兜底。
/// 都找不到返回 None：配置里仍然写默认路径（用户一眼看懂该填什么），
/// 点的时候会被告知"找不到，请选一下"。
pub fn find_eudic_exe() -> Option<String> {
    let mut cands: Vec<String> = Vec::new();
    for env in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA"] {
        if let Ok(base) = std::env::var(env) {
            if !base.trim().is_empty() {
                cands.push(format!("{}\\eudic\\eudic.exe", base));
            }
        }
    }
    cands.push(EUDIC_EXE_DEFAULT.to_string());
    cands.push(r"C:\Program Files (x86)\eudic\eudic.exe".to_string());
    for c in &cands {
        if std::path::Path::new(c).is_file() {
            crate::win::log(&format!("eudic: 常规目录里找到了 {c}"));
            return Some(c.clone());
        }
    }
    // 装在自定义目录的：安装器一般会在 App Paths 里留一条默认值。
    for name in ["eudic.exe", "Eudic.exe"] {
        if let Some(p) = crate::win::app_paths_exe(name) {
            return Some(p);
        }
    }
    // 最后一层：开始菜单 / 桌面上的快捷方式（绿色安装版常常什么都没有，
    // 只留一个「欧路词典 eudic.lnk」—— 解开它就知道装在哪了）。
    if let Some(p) = crate::win::shortcut_exe_path("eudic.exe", &["eudic", "欧路"]) {
        return Some(p);
    }
    None
}

/// 内置软件引擎清单（目前只有欧路词典）。
///
/// kind=search：选中的词交给 -w 参数查词；admin=false 是刻意的 ——
/// 查词是高频动作，勾了每次点都要弹 UAC。需要时在设置里可自己勾上。
pub fn builtin_apps() -> Vec<ExternalApp> {
    vec![ExternalApp {
        id: EUDIC_APP_ID.to_string(),
        name: "欧路词典".to_string(),
        url: find_eudic_exe().unwrap_or_else(|| EUDIC_EXE_DEFAULT.to_string()),
        kind: "search".to_string(),
        args: EUDIC_ARGS.to_string(),
        admin: false,
    }]
}

/// 第一次跑到这个版本时，把内置软件引擎写进配置。
///
/// 返回 true = 配置被改过，**调用方负责 save**（这里不落盘，方便单测）。
/// 只做一次：用户把「欧路词典」删掉是他的决定，下次启动不能偷偷补回来。
pub fn seed_builtin_apps(cfg: &mut Config) -> bool {
    if cfg.apps_builtin_seeded {
        return false;
    }
    cfg.apps_builtin_seeded = true;
    for app in builtin_apps() {
        // 判重三条：同一个 id、同一个名字、或者**指向同一个 exe**。
        // 第三条是给"用户在我内置之前就自己加过欧路词典"的情况留的 ——
        // 名字他可能写成「欧路」「词典」，但 exe 骗不了人：再加一条就是
        // 横条上并排两个一样的格子。
        let same_exe = |a: &ExternalApp| {
            match (app_local_path(&a.url), app_local_path(&app.url)) {
                (Some(x), Some(y)) => x.eq_ignore_ascii_case(&y),
                _ => false,
            }
        };
        if cfg
            .apps
            .iter()
            .any(|a| a.id == app.id || a.name == app.name || same_exe(a))
        {
            crate::win::log(&format!(
                "config: 已经有指向同一个程序的软件引擎，不再重复写「{}」",
                app.name
            ));
            continue;
        }
        crate::win::log(&format!(
            "config: 内置软件引擎「{}」-> {} {}",
            app.name, app.url, app.args
        ));
        // 哨兵一起进横条：第一次装完就能直接看到「欧路词典」那一格，
        // 之后可以像别的引擎一样拖位置、换图标、移出去。
        let key = app_icon_key(&app.id);
        cfg.apps.push(app);
        if !cfg.bar_list.iter().any(|k| k == &key) {
            cfg.bar_list.push(key);
        }
    }
    true
}

/// 软件引擎的图标键（@app:<id>）—— 换图标、从程序取图标都用它。
pub fn app_icon_key(id: &str) -> String {
    format!("{}{}", APP_PREFIX, id)
}

/// 生成一个不会撞的 app id。
///
/// 时间戳（毫秒）+ 进程内自增。⚠ 老写法是 `format!("{ms:x}{n:x}")` 再
/// `truncate(12)` —— 毫秒位就有 12+ 字符，序号被整段切掉，**同一毫秒里
/// 连点两次「添加」就撞 id**（哨兵按 id 钉，撞了就是两个格子抢同一个软件）。
/// 现在改成：毫秒只保留低位、序号放后面且绝不参与截断。
pub fn new_app_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // base36 压一下长度：config.json 里这一串要出现两次（apps.id + bar_list 哨兵）
    let ms_hex = format!("{ms:x}");
    // 毫秒取低 9 位（36 bit，约 3.4 年才绕回）+ 序号原样接在后面。
    // 软件总数有 60 上限，序号实际不超过两位，整串最长 12 字符。
    let keep = ms_hex.len().saturating_sub(9);
    format!("{}{n:x}", &ms_hex[keep..])
}

/// 一个网格页。内容 = 格子里的项（引擎名 / 哨兵名），顺序即显示顺序。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct GridPage {
    /// 稳定 id（`p1` / `p2`…）。应用绑定引用的就是它 —— 改名不影响绑定。
    pub id: String,
    /// 显示名（用户可改）
    pub name: String,
    pub items: Vec<String>,
}

/// 「某个应用默认打开哪一页」。
///
/// `app` 存**进程名**（`chrome.exe`），不区分大小写；允许 `*` 通配
/// （`*chrome*` / `code*`）。为什么不用窗口标题：标题随文档变，绑不住；
/// 用全路径又会因为更新/快捷方式不同而失配。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct GridAppPage {
    pub app: String,
    pub page: String,
}

/// 「某个应用用哪份横条内容」的专项配置。
///
/// 和网格页的 `GridAppPage` 是**同一套匹配规则**（精确 > 通配、通配里更长更优先、
/// 并列取先配的），但存的东西不一样：横条没有"多页"概念，所以这里直接存一份
/// **完整的内容列表**，命中时整体取代 `bar_list`（默认横条）。
///
/// 为什么不像网格那样先建"横条页"再引用：横条的默认内容就是 `bar_list` 这一份，
/// 绝大多数用户只需要"某个软件少几颗按钮"，多一层页管理反而要维护两处内容。
/// 将来若真要"横条也多页"，把 `items` 换成 `page: String` 即可，匹配逻辑不动。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct BarAppItems {
    /// 进程名（`chrome.exe`），大小写不敏感，允许 `*` 通配。
    pub app: String,
    /// 这个应用看到的横条内容。空 = 视为"没配"，回退 `bar_list`。
    pub items: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// 鼠标拖选就弹
    pub trigger_select: bool,
    /// 用某个功能时，在**屏幕右下角**弹一条通知告诉用户"当前正在使用什么功能"。
    ///
    /// 默认开：这是用户点名要的"用了什么、有没有生效"的即时反馈；
    /// 嫌吵可以在 设置 → 通用 里关掉（关掉之后不再产生任何通知）。
    /// **默认关**（v2.23.64：用户口径「提示好烦人」）。
    ///
    /// 这个开关控制右下角「已使用：xxx」的小提示条。以前默认开 —— 用户每用一项
    /// 功能就冒一条，很快就被当成噪音。想要的人可以在设置里打开。
    #[serde(default)]
    pub notify_feature: bool,
    /// 一次性迁移标记（v2.23.64）：老配置里 `notify_feature` 是 true，
    /// 光改默认值救不了他们 —— 这里记一笔"已经按新口径关过一次"。
    #[serde(default)]
    pub notify_quiet_migrated: bool,
    /// 右下角提示**显示几秒**（1~15，默认 3）。
    ///
    /// v2.6.8：提示从"系统通知"换成应用自己画的小窗，时长终于能自己定 ——
    /// 系统通知的时长是操作系统说了算的，用户当时抱怨的正是"弹得频繁、还关不掉"。
    #[serde(default = "default_notify_seconds")]
    pub notify_seconds: u32,
    /// **已废弃**（v2.23.54）：Ctrl+C 不再唤起横条。
    ///
    /// 保留字段只为兼容老配置（反序列化不报错、备份能来回倒）。
    /// 现在**没有任何代码**读它来决定要不要唤起；默认值也改成了 false。
    pub trigger_copy: bool,
    /// 开机自启
    pub auto_start: bool,
    /// 图标边长（CSS px）
    pub icon_size: u32,
    /// 横条不透明度（30-100）
    pub alpha: u32,
    /// 横条**待机（鼠标没悬停）时**的不透明度（10-100）。
    ///
    /// 交互：横条弹出后先按这个值半透明地「让开」屏幕内容，鼠标一悬停就
    /// 平滑过渡到完全不透明（`.bar.qs-dim` → 去掉该类，CSS transition）；
    /// 鼠标移开又回到待机值。设成 100 等于关掉这套行为（和以前一样）。
    ///
    /// ⚠ 旧 config.json 里没有这个字段时按 45 处理（升级即生效，但远没到
    ///    看不见的程度；想要旧行为把滑块拉到 100 即可）。
    #[serde(default = "default_dim_alpha")]
    pub bar_dim_alpha: u32,
    /// 渐隐延迟（毫秒）：横条弹出后**先保持不透明**，过了这么久才平滑淡到
    /// `bar_dim_alpha`。0 = 立即变淡（v1.5.20 及以前的旧行为）。
    ///
    /// 用户原话：「初始应为不透明，经过一段时间后才逐渐变为透明」。
    /// 以前只有"淡到多少"，没有"何时开始淡"，于是 bar.js 在登场那一帧就挂
    /// qs-dim —— 横条一出现就是半透明的。
    #[serde(default = "default_dim_delay_ms")]
    pub bar_dim_delay_ms: u32,
    /* v2.23.131：这里原本是「液态玻璃」的九颗配置项 —— `bar_glass`（总开关）、
     * `bar_glass_refraction` / `bar_glass_bevel` / `bar_glass_frost` /
     * `bar_glass_aberration` / `bar_glass_spec` / `bar_glass_tint`（材质参数）、
     * `bar_glass_live` / `bar_glass_fps`（实时抓屏）。
     *
     * 两套外观（液态玻璃 + 磨砂）已从产品里摘掉，横条只保留默认底板，
     * 这九项连字段一起删除。老 config.json 里的 `barGlass*` 会被 serde
     * 忽略（未知字段不报错），升级无感 —— 也正是"回到默认外观"想要的结果。 */
    /// 图标风格："auto" = 用内置图标（缺图标时退字母）；"letter" = 一律字母徽标
    pub icon_style: String,
    /// 「统一图标大小」：自动量出每个图标**实际画面**的大小，把自带透明留白的
    /// 图标放大到和铺满型图标一样的视觉尺寸。
    ///
    /// 默认开。各来源图标的画布留白差别很大（内置 SVG 多数铺满，
    /// 用户自己换的 PNG 往往只剩 84%~96%），不归一就会一排大小参差不齐。
    /// 关掉则完全按原图显示（给不喜欢自动补偿的用户留后路）。
    pub unify_icons: bool,
    /// 横条胶囊的内边距（CSS px，0-12）
    pub bar_padding: u32,
    /// 圆角大小（CSS px，0-18）。一套值同时决定横条胶囊、图标按钮、
    /// 设置页预览的圆角，改一处就能整体从「方正」调到「全圆」。
    pub item_radius: u32,
    /// 横条与设置窗口共用的明暗皮肤：
    ///   "system" = 跟随系统日/夜间模式（默认）
    ///   "light"  = 恒定亮色
    ///   "dark"   = 恒定暗色
    ///
    /// #148 起横条不再「自动取色」（从当前软件窗口 UI 上采主色那条链路已删），
    /// 明暗只由这一条决定；老 config.json 里的 `auto_color` 字段被 serde
    /// 忽略，无感升级。
    pub theme: String,
    /// v2.23.66 的 `system → page` 迁移是否已经做过。
    ///
    /// ⚠ 没有这个标记时，用户每次手动选「跟随系统」都会被启动迁移改回
    /// 「跟随页面」—— 设置页看起来像"保存不上"。迁移只对升级前的老配置
    /// 跑一次，之后 `system` 是合法选择。
    #[serde(default)]
    pub theme_migrated: bool,
    /// 弹出/展开动画
    pub animations: bool,
    /// 浮层投影（横条/面板/右键菜单下方的柔和阴影）。
    /// 默认**关闭**：投影会占掉一圈窗口空间，且深浅底下的观感差别很大，
    /// 交给用户自己按需打开。
    pub shadow: bool,
    /* v2.23.131：`bar_blur`（磨砂强度 0-32）和 `bar_bg_alpha`（磨砂底板透明度）
     * 连同 `default_bar_bg_alpha()` 一起删除 —— 磨砂整套外观没了，这两颗
     * 滑块留在这里只会让设置页显示两个不起作用的控件。
     * 底板回到纯色：`--qs-bg-fill` 的 alpha 恒等于「横条不透明度」。 */
    /// 横条固定出现在鼠标指针位置。
    ///
    /// false（默认）= 贴着选中的文字弹（文字下方放不下就自动翻到上方）；
    /// true = 一律贴着鼠标指针弹，适合「复制完就想在鼠标那儿点一下」的场景。
    ///
    /// 注意 Ctrl+C 那条触发路径**始终**跟随鼠标：那条路没有可靠的"文字在哪"信息，
    /// 而且用户按 Ctrl+C 时手指就在键盘上、鼠标也刚动过，贴鼠标反而更顺手。
    pub anchor_at_mouse: bool,
    /// 横条弹出时优先贴在选中文字的哪一侧：
    ///   `"above"` = 文字**上方**（默认，老行为）
    ///   `"below"` = 文字**下方**
    ///
    /// 用户 2026-10-24 原话：「还要可以选择横条是在选中文字的上方还是下方」。
    ///
    /// 这只是**首选方向**：首选那一侧放不下时照样会自动翻到另一侧
    /// （老逻辑就是"上方优先、放不下翻下方"，默认值沿袭这一行为）。
    /// 「跟随鼠标」打开、或走 Ctrl+C 那条路触发时本项无效 —— 那两条路
    /// 没有可靠的"文字在哪"信息，一律贴鼠标。
    #[serde(default = "default_bar_pos")]
    pub bar_pos: String,
    /// 收藏夹。`groups` 是一级目录；每个 group 里既能直接放 items，
    /// 也能放 children（二级目录）—— 用户要求最多两级。
    /// 放进横条的哨兵是 `@fav:<groupId>`（见 FAV_PREFIX）。
    /// 图片以 dataURL 形式存（导入时已压缩），所以跟着 config.json 一起备份/恢复。
    #[serde(default)]
    pub favorites: Vec<FavGroup>,
    /// 唤起收藏夹的组合键，如 "Ctrl+Alt+F"。空串 = 没启用。
    #[serde(default)]
    pub fav_hotkey: String,
    /* ------------------------ Ctrl+C 网格页 ------------------------
     *
     * 用户口径（2026-10-30）：选中文字弹的那根横条不动；**Ctrl+C 弹的是另一个
     * 网格页面**，内容与样式都要和横条分开，互不干扰。
     *
     * 为什么不做成第二个窗口：横条窗口本来就承载"会变高变宽的浮层"（收藏面板、
     * 引擎面板都是它），尺寸由前端量完 `layout_bar` 回填。网格页复用的正是这套，
     * 少一个窗口就少一套定位/焦点/单实例的坑（"保留现有架构"）。
     */
    /// 唤起网格页的快捷键。**默认 `ctrl+shift+g`**（G = grid），用户可完全自定义。
    ///
    /// ⚠ v2.12.6：默认值从 `ctrl+c` 换成 `ctrl+shift+g`。
    /// 老默认值等于把**系统复制**抢走了 —— 用户在任何一个软件里按 Ctrl+C 想复制，
    /// 屏幕上都会冒出网格页（用户报的"干扰正常复制"）。而且它是**默认值**，
    /// 新装用户一上手就被打扰，却不知道是自己哪个设置惹的。
    /// 现在：Ctrl+C 只做复制；想唤网格请用默认的 ctrl+shift+g 或自己录一个。
    /// 老配置里的 `ctrl+c` 由 `migrate_legacy_grid_hotkey` 在读取时换掉。
    #[serde(default = "default_grid_hotkey")]
    pub grid_hotkey: String,
    /// **快捷键独占**（v2.23.6，默认开）：热键撞车时只激发本软件，不再传给别的程序。
    ///
    /// # 为什么要有这个开关
    ///
    /// 用户原话：「在这个软件里面设置快捷键，但这个快捷键跟系统的其他快捷键冲突的
    /// 情况下，那要保证这个快捷键只会激发我们这个软件里的功能。」
    ///
    /// 实现是从低级键盘钩子里**吞掉**这次按键（返回 `LRESULT(1)`），只放行给我们
    /// 自己的消费线程。所以它同时也意味着：**别的软件再也收不到这个组合**，
    /// 包括系统里那些用 `RegisterHotKey` 抢占同一个组合的工具。
    ///
    /// 默认开，是因为"录了个快捷键却发现另一家的也一起弹"是更常见的痛点；
    /// 但这是个有副作用的开关（会改变其它软件的行为），所以留成可关。
    ///
    /// ⚠ 吞不掉的情况（系统在更上层就截获了，任何用户态钩子都拦不住）：
    /// `Ctrl+Alt+Del`、`Win+L`、`Win+Tab` 这类；设置页会提示。
    #[serde(default = "default_true")]
    pub hotkey_exclusive: bool,
    /// 网格行数（1-10）
    #[serde(default = "default_grid_rows")]
    pub grid_rows: u32,
    /// 网格列数（1-10）
    #[serde(default = "default_grid_cols")]
    pub grid_cols: u32,
    /// 单元格宽（CSS px，40-260）
    #[serde(default = "default_grid_cell_w")]
    pub grid_cell_w: u32,
    /// 单元格高（CSS px，40-200）
    #[serde(default = "default_grid_cell_h")]
    pub grid_cell_h: u32,
    /// 网格页（多页）。老配置里这里是空的 —— 读配置时会用 `grid_list`
    /// 自动补出一页「默认」，见 `normalize_grid_pages`。
    #[serde(default)]
    pub grid_pages: Vec<GridPage>,
    /// 默认网格页的 id（没给任何应用绑定页时用它）。空 = 第一页。
    #[serde(default)]
    pub grid_default_page: String,
    /// 「哪个应用用哪一页」的绑定表。`app` 是进程名（如 `chrome.exe`），
    /// 允许 `*` 通配；`page` 是 `grid_pages` 里的 id。
    #[serde(default)]
    pub grid_app_pages: Vec<GridAppPage>,
    /// 网格里放哪些项（引擎名 / 哨兵名，顺序即显示顺序）。
    /// 空列表 = 暂未单独配置，回落到横条的 `bar_list`（升级上来的老用户
    /// 第一次按 Ctrl+C 不会看到一片空白）。
    #[serde(default)]
    pub grid_list: Vec<String>,
    /// 格子之间的间距（px，0–24）
    #[serde(default = "default_grid_gap")]
    pub grid_gap: u32,
    /// 单个格子的圆角（px，0–24）。和横条的「圆角」分开 ——
    /// 格子在网格里更大，跟横条用同一个值会显得过圆或过方。
    #[serde(default = "default_grid_radius")]
    pub grid_radius: u32,
    /// 格子里**要不要显示名称**（`false` = 只显示图标，格子更紧凑）。
    ///
    /// 用户口径："有些格子图标已经很清楚了，名称反而占地方"。默认 `true` ——
    /// 名称是"这格是干什么的"的主要线索，不能默认藏起来。
    #[serde(default = "default_true")]
    pub grid_show_label: bool,
    /// **单项显示样式覆盖**（v2.7.0）：键 = 格子里存的名字（引擎名 / `@ocr` / `@go:<id>` …），
    /// 值 = `icon`（只显示图标）/ `text`（只显示名称）/ `both`（图标 + 名称）。
    ///
    /// 没写进这张表的格子都跟着 `grid_show_label` 走 —— 用户口径：
    /// 「网格级设置作为默认样式，某一项可单独设置」。典型用法：
    /// 智能直达那一格的备注是一长串网页标题，只显示文字反而更好认。
    /// 值不合法的一律当"没设置"（见 `grid_item_style_valid`）。
    #[serde(default)]
    pub grid_item_style: std::collections::BTreeMap<String, String>,
    /// 是否启用网格页。关掉后快捷键不再唤起它（内容与配置都留着）。
    #[serde(default = "default_true")]
    pub grid_enable: bool,
    /// 点格子时的行为：`auto` = 有文字就搜、没文字开首页（默认）；
    /// `home` = 永远打开引擎首页（把网格当"书签面板"用）。
    #[serde(default = "default_grid_click")]
    pub grid_click: String,
    /// 点空白格子时是否弹出「添加内容」面板。
    /// 关掉后空位只作占位 —— 给"怕误触"的用户一个开关。
    #[serde(default = "default_true")]
    pub grid_allow_add: bool,
    /// 「网格内容」是否已经从横条**播种**过（只播一次）。
    ///
    /// 为什么要这个标记：升级上来的用户第一次按 Ctrl+C 应该看到东西，
    /// 而不是一片虚线空格；但用户点「清空」之后又必须真的是空的 ——
    /// 用"空列表就回落到横条"实现前者，第二条就永远做不到。
    /// 所以改成一次性播种：播完置 true，之后空就是空。
    #[serde(default)]
    pub grid_seeded: bool,
    /// 备份密码。非空时，所有备份（云端上传 + 本机导出）都会用它做
    /// AES-256-GCM 加密（密钥用 Argon2id 从这个密码派生）。
    /// 和 WebDAV 密码一样只存本机 config.json。
    #[serde(default)]
    pub backup_password: String,
    /// 收藏夹面板被用户手动拉过的长宽（px），按目录各记各的。
    /// 键 = `@fav:<id>`（横条目录）/ `_root`（快捷键唤起的收藏夹根视图）。
    #[serde(default)]
    pub fav_panel_sizes: std::collections::BTreeMap<String, Vec<f64>>,
    /// 网格页「添加到这一格」选板被用户拖出来的长宽（`[宽, 高]`，逻辑 px）。
    ///
    /// 空 = 还没拖过，用默认的 560×470。用户原话：「调整之后以后都这样」——
    /// 所以右下角抓手松手就落库，重启之后还是这个尺寸（不是只管本次运行）。
    #[serde(default)]
    pub pick_size: Vec<u32>,
    /// 启动时自动以管理员身份重启自己。
    ///
    /// 默认开：只有管理员进程才把 Ctrl+C 送进同样是管理员的程序（任务管理器、
    /// 各种以管理员装的编辑器……里选词才不会哑火）。关掉之后下次启动就是普通权限。
    pub auto_elevate: bool,
    /// 松手之后等多少毫秒才弹横条（0 = 立刻弹）。
    /// 调大一点可以避开「手还在拖就已经弹出来」的观感。
    pub delay_ms: u32,
    /// 横条弹出后，多少秒没有任何操作就自己收起来（0 = 不收）。
    ///
    /// 用户 2026-10-23 原话：「还要给横条有一个时间逻辑，比如说横条出来了 5 秒，
    /// 但 5 秒没有任何的操作，那么就消失，这个时间逻辑在设置当中可调」。
    ///
    /// 判定在前端（`ui/bar.js`）：横条弹出、且**没打开面板/菜单**时开始计时，
    /// 指针移进横条、点击、按键、滚轮都会重置。只在横条那一排图标上生效 ——
    /// 用户打开「更多引擎」面板正在翻目录，那显然不算"没有任何操作"。
    #[serde(default = "default_bar_idle_sec")]
    pub bar_idle_sec: u32,
    /// 横条弹出后，鼠标离**横条矩形**超过多少像素就收起来（0 = 不收）。
    ///
    /// 用户原话：「如果横条出来之后，如果鼠标移动了很大的一个范围，那么就说明
    /// 这个横条是不会需要的，那这个时候横条就要消失」。
    ///
    /// 判定在 Rust（`bar_away_guard`）：只有全局钩子/轮询才看得见横条外面的
    /// 指针，页面里收不到那些事件。指针贴着横条时会把"基准点"跟着挪过去，
    /// 所以"从远处移向横条"不会被误判成"走开了"。
    #[serde(default = "default_bar_away_px")]
    pub bar_away_px: i32,
    /// **划选**没取到任何文字时**不弹**横条（默认开）。
    ///
    /// 这是"误触乱弹"的主要来源：拖窗口 / 拖滚动条 / 拖画布都会触发一次
    /// `mouseup` 取词，三条通道全失败时老版本照样弹一条**空横条**
    /// （r89 为"任何情况都要弹"加的兜底）。现在默认收紧：没文字就不弹。
    /// 真遇到自绘界面（游戏、部分 Electron / Qt 程序）划词取不到词的用户，
    /// 可以在设置里把这个开关关掉，回到"无论如何都弹"。
    ///
    /// ⚠ **只管划选这一条路**（2026-10-24 用户口径）：Ctrl+C 是用户主动按下的
    /// 第二条唤起通道，不适用这个开关 —— 它哪怕没复制到内容也一定弹
    /// （见 `main.rs` 的 `ctrl_copy_bar`）。两条路的"误触"性质完全不同：
    /// 拖动到处都是，Ctrl+C 只有真的按了才有。
    #[serde(default = "default_true")]
    pub bar_need_text: bool,
    /// 横条上是否显示「★ 收藏」（快捷收藏）。
    ///
    /// v2.23.68：它不属于引擎目录，是横条的一颗固定按钮 —— 设置页里单独给
    /// 一行开关（用户报「设置里看不到收藏」）。默认开。
    #[serde(default = "default_true")]
    pub fav_quick_show: bool,
    /// v2.23.71 的 `@favquick` 并入 `bar_list` 是否已经迁移过。
    ///
    /// 没有这个标记时，每次启动都会因为 `fav_quick_show=true` 把它补回来，
    /// 用户「移出横条」永远不生效；导出/导入也会在别的机器上被重新加回。
    #[serde(default)]
    pub fav_quick_migrated: bool,

    /// **横条的触发方式**（v2.14.0）：`always` / `ctrl`，两者互斥。
    ///
    /// · `always`（默认，等于老行为）：正常选中文字就弹；
    /// · `ctrl`：**只有按住 Control 键**选中文字才弹；没按 Ctrl 的拖选一律不弹。
    ///
    /// 为什么用一个字符串枚举、而不是两个 bool：用户口径是"两种方式互斥、
    /// 不能同时启用"。两个独立开关一定能同时为真，之后"谁优先"又是一场扯皮；
    /// 用一个值表达，从数据结构上就不存在"并行生效"这种状态。
    ///
    /// 兼容：老配置里没有这个键 → serde 走 `default_bar_trigger_mode()` =
    /// `always`，与升级前行为**完全一致**（不会因为升个版本就变成"必须按 Ctrl"）。
    #[serde(default = "default_bar_trigger_mode")]
    pub bar_trigger_mode: String,
    /// 框选之后是否**停下来给调整/换用途**（v2.16.0 引入，v2.23.3 改成默认关）。
    ///
    /// · false（默认）：松开鼠标**立刻执行你打开的那个功能** ——
    ///   从哪颗按钮/AI 快捷键进的框选，就跑哪一个（识别 / 识图 / 二维码）。
    ///   不出现手柄、不出现动作条、不问你第二遍。
    /// · true：松手后停在选区上 —— 四角出手柄可拖角微调，旁边浮出动作条
    ///   可临时换成识别 / 翻译 / 识图 / 二维码 / 复制图片，双击或回车才执行。
    ///
    /// # 为什么默认改成了 false（v2.23.3）
    ///
    /// 用户原话（两次反馈，第二次是"完全没修好"）：
    ///   「我通过文本识别功能，就只要文本识别功能就可以了，不要识图，不要翻译，
    ///     也不要二维码。需要相关的功能，我会特别打开的。」
    ///
    /// 也就是说：**入口已经表达了用途**，框完再摆一排"你要哪个"属于多此一问。
    /// v2.23.2 试过"停 0.6 秒后自动执行"，仍然要弹那条动作条 —— 用户仍然认为
    /// 没修好。所以改成默认直接执行；调整/换用途留成显式选项。
    ///
    /// ⚠ 字段名从 `region_hold` 改成了 `region_adjust`：**极性没变**
    ///   （true 一直就是"停"），变的是**默认值**（true → false）。
    ///   正因为默认值反了，光改 `#[serde(default)]` 没用 —— 老配置里那个
    ///   显式的 `regionHold: true` 会继续压着新默认，用户升级后看到的还是
    ///   "框完先停一下"。换个键名，老键被 serde 当未知键忽略，老用户就
    ///   自动落到新默认上，不需要写任何迁移代码。
    #[serde(default)]
    pub region_adjust: bool,
    /// 上次在动作条上点的那一个动作（`""` = 还没点过）。
    ///
    /// 用途只有一个：**下次双击执行它**。用户如果固定用来"翻译截图"，就不必每回
    /// 都去点一下按钮 —— 双击已经是最省的鼠标动作了。
    ///
    /// 存的是动作名（`ocr` / `trans` / `img` / `qr` / `copy`），由 `region_action`
    /// 在后端写入（不在页面里写：页面提交完就被销毁，那条 IPC 很可能发不出去）。
    /// 白名单之外的脏值一律当空串，回落到"按这次框选的用途执行"。
    #[serde(default)]
    pub region_last_action: String,
    /// 生效范围："off" = 全部软件；"blacklist" = 列出的软件里不弹；
    /// "whitelist" = 只在列出的软件里弹。
    pub filter_mode: String,
    /// 进程名列表（如 notepad.exe），不区分大小写
    pub filter_list: Vec<String>,
    /// OCR 功能总开关。关掉之后横条上的 OCR 按钮、Ctrl+Alt+O、托盘菜单项统统失效 ——
    /// 不用 OCR 的人可以收干净，避免误碰。
    ///
    /// r76：补上 `#[serde(default)]`。这个字段以前**没有** default，配置里少了它
    /// （手改文件 / 老版本留下 / 探针写的最小配置）时 serde 直接反序列化失败，
    /// 整份 load() 落到默认值上 —— 用户看到的是"设置全丢了"。
    /// 默认值 `ocr_enable: true`，与 `Default for Config` 保持一致。
    #[serde(default = "default_true")]
    pub ocr_enable: bool,
    /// 百度智能云文字识别的 API Key
    pub ocr_key: String,
    /// 同上，Secret Key
    pub ocr_secret: String,
/// 识别语言。
///
/// ⚠ 百度通用识别只认 `CHN_ENG`（中英混合）/ `ENG`（纯英文）……这一串枚举，
/// **没有「纯中文」这个值**。旧版本这里存过 `CHN`，发出去百度会回参数错误
/// （错误码 1/2/3），表现就是「配对了也识别不出来」。所以读配置时统一归一。
pub ocr_lang: String,
/// 用高精度版（accurate_basic）还是标准版（general_basic）。
///
/// 默认 **false**：标准版注册即送每日 500 次免费额度，而高精度版是**按量付费**
/// 的（0.005 元/次）。绝大多数用户没开通付费，默认给高精度等于一用就报错。
/// 勾了之后若高精度没权限，代码会自动降级回标准版，只是会提示一句。
pub ocr_accurate: bool,
    /// OCR 用哪个引擎：`windows`（Win10/11 内置 OCR，离线、免费、更快）或
    /// `baidu`（百度云，需要 API Key，按量计费）等十几家。
    ///
    /// **默认 `windows`**（v3.0.1 起）。反过来"百度更稳"的理由是"没装语言包时
    /// 本地会失败"——但新装用户**根本没有百度 Key**，默认给一家要密钥的引擎就是
    /// "第一次点 OCR 必然失败"，配了之后还会悄悄烧额度。没语言包那条路由
    /// `ocr::ocr_dep_check()` 负责：它会明确告诉用户去装什么（每次会话最多提示
    /// 一次、并打开对应的系统设置页），比"静默失败 + 计费"更可解释。
    /// 想要在线引擎的人在设置里切一下就行，老配置里已有的值不受影响。
    pub ocr_engine: String,
    /// 双引擎并行识别（**r47 起废弃**，只留着读老配置做一次性迁移）。
    ///
    /// ⚠ 用户 r47 原话：「删除双引擎并行识别，因为原来双引擎并行识别就是为了
    ///   实现百度和本地的同时显示，但现在 ocr 这么多，那你怎么同时双行呢」。
    ///   它被 `ocr_multi` 取代 —— 不再是一个"开/关"，而是"选哪几家一起跑"。
    ///   迁移规则见 `Config::migrate_legacy`：老配置里这个开关是 true 的，
    ///   迁成 `ocr_multi = ["windows"]`（= 本地作为"额外同时跑"的那一家），
    ///   行为与升级前**逐字一致**，用户想关掉就取消勾选。
    pub ocr_parallel: bool,
    /// **同时识别**的引擎（r47 新增，取代 `ocr_parallel`）。
    ///
    /// 语义（口径来自用户）：
    ///   · `ocr_engine` 是**默认引擎**，任何一轮识别它一定参与；
    ///   · 这个列表是"**另外还要一起跑**的引擎"（不含默认引擎），可空；
    ///   · 真正参与一轮识别的 = `[默认引擎] + 这个列表`（去重后的
    ///     `ocr_run_engines`），结果页**只显示这些** —— 用户原话：
    ///     「同时也只会显示自己选择的那一个」「就算我打开了，也要我把本地的
    ///     识别引擎添加在多引擎识别里面，它才可以」。
    ///
    /// ⚠ 本地（`windows`）不再被**默认**塞进来：老代码的并行写死
    ///   `["windows", 在线那家]`，于是关掉并行之后结果页仍冒出"本地识别"
    ///   可点 —— 那正是用户报的 bug。现在本地要和别家一样被显式选中才参与。
    #[serde(default)]
    pub ocr_multi: Vec<String>,
    /// **结果窗是否固定在默认引擎那一档**（r49 新增，默认**开**）。
    ///
    /// 用户原话：「如果我先选硅基流动，然后在里面选同时显示本地 ocr，那这时候
    ///   硅基流动没跑出来，ocr 窗口会先跳到本地 ocr，照理来说就算没跑出来也应该
    ///   还是硅基流动的窗口，只是说我可以可选的点本地 ocr，而不能你自作主张
    ///   自动给我跳到本地 ocr」。
    ///
    /// 语义：
    ///   · `true`（默认）= 一轮识别结束后，结果窗**始终停在默认引擎**（`ocr_engine`）
    ///     那一档 —— 它还没回来就显示它的等待文案，回来了就地填上；想看他家自己点。
    ///   · `false` = 旧行为：谁先出字就先显示谁，等默认引擎出字了再自动切回去。
    #[serde(default = "default_true")]
    pub ocr_stay_default: bool,
    /// OCR 文本整理的**默认**开关（需求 7：设置 → 文字识别 里选默认开/关）。
    ///
    /// ⚠ 结果页那几颗按钮（去乱码 / 全角半角 / 合并换行 / 去空格）点的是
    ///   **这一轮**的临时覆盖，不改这里 —— 见 main.rs 的 OCR_CLEAN_OVERRIDE。
    ///   语义分开是有意的：设置是"我默认要什么"，按钮是"这张图我想怎么整理"。
    ///
    /// 去乱码：U+FFFD 替换符 / C0·C1 控制字符 / 零宽字符 / BMP 私用区。默认**关**。
    pub ocr_clean_garbage: bool,
    /// 空格档位：`off` / `smart`（只留单词间与中英之间的空格）/ `force`（除换行外全删）。
    /// 默认 `smart` —— 与老版本行为一致（那时固定走智能清理）。
    pub ocr_clean_space: String,
    /// 全角 → 半角：只动 ASCII 的全角镜像（ＦＦ０１..ＦＦ５Ｅ）与表意空格。默认**关**。
    pub ocr_clean_width: bool,
    /// 合并硬换行（PDF / 窄栏复制断行的修复）。默认**关** —— 它会改变排版，
    /// 该不该合并因材料而异，让用户自己决定。
    pub ocr_clean_unwrap: bool,
    /// 每家在线 OCR 引擎的凭据（需求 2：引擎从 2 家变成 14 家）。
    ///
    /// 键 = 引擎 id（见 `ocr_engines::ENGINES`），值 = 那家的密钥/模型/base。
    /// 分四个 map 而不是一个嵌套结构，是为了让"只改某一家某个字段"这件事
    /// 在 JSON 里也能一眼看懂、手改不容易写错。
    ///
    /// ⚠ 百度那两家**保留老字段** `ocr_key` / `ocr_secret`：老用户的密钥
    ///   存在那里，读的时候会回退过去（见 main.rs 的 ocr_creds），
    ///   所以升级上来不会"Key 突然没了"。
    pub ocr_keys: HashMap<String, String>,
    pub ocr_secrets: HashMap<String, String>,
    pub ocr_bases: HashMap<String, String>,
    pub ocr_models: HashMap<String, String>,

    /* ---------------- v1.5.16：翻译（多引擎，对齐 OCR 那套） ---------------- */
    /// 翻译功能总开关。关掉后横条上的翻译按钮不渲染、OCR 窗口里的翻译入口也失效。
    ///
    /// 默认**开**：真正的"入口"是 bar_list 里那个 `@trans` 哨兵 —— 用户把它加进
    /// 横条才会看见按钮，所以这里开着的默认值不会凭空多出个按钮。
    #[serde(default = "default_true")]
    pub trans_enable: bool,
    /// 翻译按钮要不要待在横条上（默认 **true**）。
    ///
    /// 和 `img_add_to_bar` 完全同一套：横条上的成员资格以 `bar_list` 里有没有
    /// `@trans` 为准，这份字段只是**"用户自己把它移出过"的记忆**。
    ///
    /// # 为什么必须有（v2.23.80 修的真 bug）
    ///
    /// `ensure_trans_bar_sentinel`（v1.5.16 的升级迁移）在**每次启动**都跑：
    /// 只要 `trans_enable` 开着、`bar_list` 里没有 `@trans`，就补一根回去。
    /// 于是用户在设置里点「移出」之后，重启一次它又回到横条上 —— 用户报的
    /// 正是这个（「我把它移出之后，软件重启它竟然又会出现在横条上」）。
    ///
    /// `@img` 早就有 `img_add_to_bar` 挡着这一手，`@trans` 当年漏了。
    /// 现在两边同构：**移出 = 记下 false；加回 = 记下 true**，
    /// 迁移函数只在这位是 true 时才补哨兵。
    #[serde(default = "default_true")]
    pub trans_add_to_bar: bool,
    /// v2.23.80：`trans_add_to_bar` 的**一次性迁移标记**。
    ///
    /// 老配置里没有 `transAddToBar` 这个键（serde 会按 `default_true` 给 true），
    /// 但用户可能早就把翻译从横条上移出了 —— 直接读默认值会在升级后的第一次
    /// 启动里把它又塞回去，用户看到的就是「修了个寂寞」。
    ///
    /// 所以启动时（`init_state`，且**不是全新安装**）跑一次推断：
    /// 横条上没有 `@trans` ⇒ 用户移出过 ⇒ 把 `trans_add_to_bar` 记成 false。
    /// 只跑一次，之后完全听用户的（见 `infer_trans_bar_preference`）。
    #[serde(default)]
    pub trans_bar_migrated: bool,
    /// 默认翻译引擎（`trans_engines::ENGINES` 里的 id）。任何一次翻译它一定参与。
    pub trans_engine: String,
    /// **同时翻译**的引擎（v1.5.16，语义同 `ocr_multi`）：
    ///   · `trans_engine` 是默认引擎，一定参与；
    ///   · 这个列表是"另外还要一起翻的"（不含默认引擎），可空；
    ///   · 真正参与一次翻译的 = `[默认引擎] + 这个列表`（见 `trans_plan`），
    ///     翻译窗里**一家一个文本框并排呈现**。
    #[serde(default)]
    pub trans_multi: Vec<String>,
    /// 每家翻译引擎的凭据（v1.5.16）。键 = 引擎 id，值 = 那家的 Key/模型/base。
    /// 和 OCR 的 `ocr_keys` 那套一个路子：翻译和识别可能用不同账号/额度。
    /// 磁盘上不会明文落盘 —— 整个 config.json 是加密信封（见 `save_to`）。
    pub trans_keys: HashMap<String, String>,
    pub trans_models: HashMap<String, String>,
    pub trans_bases: HashMap<String, String>,
    /// 每家翻译引擎的**副凭据**（百度的「密钥」、有道的「应用密钥」）。
    ///
    /// 老牌那几家的凭据是"两样一起"：APP ID + 密钥 / 应用 ID + 应用密钥，
    /// 少一样都签不出请求。所以要单独一个 map（和 OCR 的 `ocr_secrets` 一个路子）。
    #[serde(default)]
    pub trans_secrets: HashMap<String, String>,
    /// 默认目标语言（语言代码，见 `trans::LANGS`）。默认 `zh`。
    ///
    /// ⚠ 这是**默认值**，不是"当前值"：翻译窗口里切了语言只影响那一次，
    ///   除非用户在窗口里点了「设为默认」—— 那个按钮才会写回这里。
    pub trans_target: String,

    /// 横条上显示哪些引擎、什么顺序（**默认横条**）
    pub bar_list: Vec<String>,
    /// 横条的**按应用专项配置**：命中的应用用 `items` 取代 `bar_list`。
    ///
    /// 空 / 缺失 = 全部应用都用默认横条（老配置读进来就是这个状态）。
    /// 校验（空项、重复、找不到定义的孤儿）在 `normalize_bar_app_items` 里做，
    /// 清空后整条绑定会被丢掉 —— 效果就是"这个应用回退默认横条"。
    #[serde(default)]
    pub bar_app_items: Vec<BarAppItems>,
    /// 横条上两条分隔线之间的样式：line（细竖线）/ dot（点状）/ space（纯留白）
    pub sep_style: String,
    /// 用户自己添加的搜索引擎
    pub custom_engines: Vec<CustomEngine>,
    /// 用户自己加的外部软件（点横条上那一格直接唤起）
    #[serde(default)]
    pub apps: Vec<ExternalApp>,
    /// 内置软件引擎（欧路词典）是否已经写过一次（v2.23.129）。
    ///
    /// 只在「第一次跑到带内置引擎的版本」时为 false —— 写完就置 true。
    /// 用户把那条删掉是他的决定，之后启动不再偷偷补回来。
    /// serde(default)：老配置读进来是 false，正好触发一次内建。
    #[serde(default)]
    pub apps_builtin_seeded: bool,
    /// 「智能直达」入口：软件 / 网址 / 文件，一条输入自动归类。
    ///
    /// `#[serde(default)]` 保证**老配置读进来是空列表**，不会因为缺字段整份配置
    /// 解析失败 —— 老版本的 config.json / .QuickAchieve 备份都能直接恢复。
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
    /// 引擎名 -> 自定义图标文件名（存在 icons 目录里）
    pub overrides: HashMap<String, String>,
    /// 引擎名 -> 自定义搜索 URL 模板（带 %s 占位符）。
    /// 给 AI 站点留的后路：官方页面哪天改了参数，用户不用等新版本，自己改一行就行。
    pub url_overrides: HashMap<String, String>,
    /// 所有 AI 引擎通用的提问后缀，例如「这句话什么意思？」。
    /// 会拼在选中的文字后面一起丢给 AI。
    pub ai_suffix: String,
    /// 引擎名 -> 该引擎专属的提问后缀（留空则用 ai_suffix）
    pub ai_suffixes: HashMap<String, String>,
    /// 点 AI 图标时，顺便把「文字 + 后缀」这份最终提问放一份到剪贴板。
    /// 各家 AI 网页对 URL 参数的支持各不相同，万一没自动填，用户 Ctrl+V 就能补上。
    pub ai_copy_prompt: bool,
    /// WebDAV 备份：服务器地址（目录形式）
    pub webdav_url: String,
    pub webdav_user: String,
    pub webdav_pass: String,
    /// 启动时同步：比较云端与本机的备份时间，谁新用谁
    pub webdav_on_start: bool,
    /// 退出时同步：把本机配置推到云端
    pub webdav_on_exit: bool,
    /// **自动更新开关**（v1.2.0 新增）。
    ///
    /// 用户口径：「自动更新它应该是一个选项……我打勾之后它才会开始自动更新」。
    /// 所以它是一个**显式的勾选框**，勾上之后：
    ///   · 每次启动时后台查一次 GitHub 上的最新版本；
    ///   · 发现比当前新 → 弹一句"有新版，要下吗"；
    ///   · 用户点了下载 → 在**程序内部**下好、校验、替换掉旧程序，不跳浏览器。
    ///
    /// 默认 **true**（勾上）：功能名就叫"自动更新"，默认不勾等于默认没这功能；
    /// 用户取消勾选后**彻底不检测** —— 不再产生任何网络请求（含启动那次）。
    /// 未勾选时「检查更新」按钮仍然可用（那是一次手动动作，不受开关限制）。
    #[serde(default = "default_true")]
    pub auto_update: bool,
    /// GitHub 个人访问令牌（Personal Access Token）。
    ///
    /// 空串 = 匿名请求 —— GitHub REST API 对匿名请求只给 **60 次/小时**，
    /// 一台机器上多开几次设置页、或者跟别的工具共用公网 IP 就会撞限流
    /// （用户报的「检查更新老是失败」就是这么来的）。
    ///
    /// 填了之后所有 GitHub 请求都带 `Authorization: Token <它>`，额度提到
    /// **5000 次/小时**，并且可以直连 API 一次把版本号/说明/下载地址全拿到
    /// （见 `update::check`）。
    ///
    /// ⚠ 这是**凭据**，两条铁律：
    ///   ① 绝不写日志、绝不拼进 URL（`update.rs` 里的日志只记"有没有令牌"）；
    ///   ② 只存本机 config.json —— 它整体是加密信封（见 `save_to`），
    ///      备份/WebDAV 上传的也是加密后的那一份。
    ///
    /// ⚠ 兼容 `用户名:令牌` 这种老格式（用户从别处抄配置时常见，Obtainium
    ///   也专门兼容过）：真正发请求前由 `update::effective_token` 取冒号后的部分。
    #[serde(default)]
    pub github_token: String,
    /// OCR 结果窗口的宽 / 高（逻辑像素）。
    /// 用户拖过窗口大小之后记下来，下次识别就按这个尺寸开 —— 免得每次都要
    /// 重新拉一遍。0 表示「还没记录过」，这时用默认的 760×620。
    ///
    /// ⚠ 这两项**不进** config_view（云端备份/导出）里。窗口大小跟屏幕尺寸绑死，
    /// 4K 台式机上存的 1400×1000 同步到小笔记本上会开出比屏幕还大的窗。
    /// 所以它只在本机 config.json 里持久化，恢复备份时由 apply_view 原样保留。
    pub ocr_win_w: u32,
    pub ocr_win_h: u32,
    /// 本地备份目录。空 = 用默认的数据目录（%APPDATA%/QuickAchieve）。
    ///
    /// 用户报过「配置到底备份到哪了都不知道」—— .bak、WebDAV 同步前的
    /// 时间戳快照、导出的 json 全都可以落到这个目录，设置在备份页可见可改。
    #[serde(default)]
    pub backup_dir: String,
    pub last_engine: Option<String>,
    // ---------------- r54：识图搜索 ----------------
    /// 识图搜索总开关。关掉之后横条上的「识图」按钮、设置里的那一栏都不出现。
    ///
    /// 默认 **true**：用户这一批专门要了这个功能，开机就该能用（与 OCR 总开关
    /// 一个口径，但那个是为了"不用的人收干净"，这个是"新功能默认可见"）。
    #[serde(default = "default_true")]
    pub img_enable: bool,
    /// **AI 抠图总开关**（r80）。用户原话：「图标的编辑功能处于可选，在设置通用
    /// 里面打开」。
    ///
    /// 默认 **false**（与 `img_enable` 相反的取舍）：
    ///   · 它需要额外**下载模型**（4.4MB~168MB），不能默认就替用户下；
    ///   · 它依赖 `onnxruntime.dll`（11.8MB，随程序分发）；
    ///   · 不开时图标编辑器走本地颜色解混算法（毫秒级、零依赖），功能不受影响。
    /// 只有用户在设置里主动打开、且选好模型之后才会走 AI。
    #[serde(default)]
    pub ai_matting_enable: bool,
    /// 用户选定的 AI 抠图模型 id（见 `aimodels::MODELS`）。
    ///
    /// 空串 = 还没选过，这时按 `aimodels::default_id()`（推荐项 u2netp）走。
    /// 存 **id** 而不是文件名：换下载源/改名都不影响用户配置。
    #[serde(default)]
    pub ai_matting_model: String,
    /// **模型存放目录**（r80g）。空串 = 用默认目录（`<数据目录>/models`）。
    ///
    /// 用户原话：「下载的模型它位置在哪儿呢？……如果我点击更换模型位置，
    /// 换完位置之后，也得软件自动的把模型都迁移过去」。
    /// 存**绝对路径**：数据目录一变（换机器/改 APPDATA），相对路径就失效了。
    #[serde(default)]
    pub ai_model_dir: String,
    /// 识图**默认引擎**。配了之后截图完成**直接**跳这个引擎，不再让用户选。
    ///
    /// 用户原话：「支持在设置中配置默认引擎，设置后截图完成即直接跳转浏览器
    /// 搜索，无需再次选择」。空串 = 没配过，这时走 `img_engines` 多选名单。
    #[serde(default)]
    pub img_default_engine: String,
    /// 识图**多选名单**：勾几个就同时搜几个，每个结果各开一个新标签页。
    ///
    /// 用户原话：「支持多选引擎，勾选多个引擎后同时进行搜索，且每个引擎结果
    /// 分别在新标签页中打开」。读进来统一过 `imgsearch::normalize_list`。
    ///
    /// 默认值见 `default_img_engines`（必应 + Google Lens，打开页面就自动粘贴）。
    #[serde(default = "default_img_engines")]
    pub img_engines: Vec<String>,
    /// 识图入口要不要加到划词横条上（用户要求「支持将入口添加到划词横条中」）。
    ///
    /// 默认 **true**：横条上 OCR 按钮旁边多一颗「识图」。
    #[serde(default = "default_true")]
    pub img_add_to_bar: bool,
    /// 识图框完的那张图**要不要留在剪贴板里**（r73，用户要求）。
    ///
    /// 默认 **false** = 用完就还：截图只是"借"剪贴板一用，搜完把它撤掉、
    /// 还原用户原来复制的东西（用户点名过「这种只是暂时的图片，不能永久的存在
    /// 电脑里面」）。
    /// 打开之后 = **留着**：搜完还能 Ctrl+V 把刚框的那张图粘到别处
    /// （发群、贴文档）。此时不还原剪贴板 —— 用户原话：「打开之后可以把节选的
    /// 图片保存到剪贴板，关闭后则使用后销毁」。
    #[serde(default)]
    pub img_keep_clip: bool,
    /// `Url` 类引擎（Google Lens / Yandex / TinEye 的"按图片地址搜"）用的
    /// 公网图片地址，由**用户自己填**。留空则那几家不参与搜索（界面会写明）。
    ///
    /// 为什么不自己做图床：本软件不替用户把截图传到第三方 —— 那会静默改变
    /// 隐私边界，用户没同意过。要这条路的人自己填地址，责任与效果都清楚。
    #[serde(default)]
    pub img_public_url: String,

    /* ---------------- r76：AI 识图的「整键延迟」 ---------------- */
    /// AI 识图引擎的按键时序：打开 AI 网址之后，过多久按一次 **Ctrl+V** 把图粘
    /// 进去；再过多**久按 Enter** 发送。两段都可以自己设。
    ///
    /// 用户原话：「这 ai 看图说是通过打开网页后的快捷键来实现一系列的功能，那么
    /// 这快捷键之间的延迟得是可以自定义设置的，比如说打开 ai 网址之后过多少毫秒
    /// 按 control 加 c，过多少毫秒再按 enter。」
    ///
    /// 为什么需要可调：这两段等待以前写死在 main.rs 里（1.2s / 900ms），对
    /// **慢机器 / 冷启动浏览器**不够（键打空了），对快站点又太久（用户干等）。
    /// 各家 AI 站的首屏速度差得很远，没有一串数字能同时讨好所有情况。
    ///
    /// ⚠ 这两段只是"第一发之前的基础等待"，真正的保证在别处：
    ///   发 Ctrl+V 之前会**核对前台真的是浏览器**，不是就重试（最多 30 次 ×
    ///   150ms）；Enter 之前也固定等 900ms 让图先上传完（见 img_paste_into_browser）。
    #[serde(default = "default_ai_paste_delay")]
    pub img_ai_paste_delay: u32,
    #[serde(default = "default_ai_enter_delay")]
    pub img_ai_enter_delay: u32,
    /// AI 识图要不要**排在最前**、并且等它按键完成再开别的识图网址（r76）。
    ///
    /// 用户原话：「如果选中了 ai 看图，那么默认 ai 看图就是最先打开最先完成的，
    /// 软件自己按完快捷键再打开其他的识图网址。」
    ///
    /// 默认 **true**：AI 那一轮先开、先按键，收尾之后才轮到别家。否则几个
    /// 标签页几乎同时往外冒，AI 站的输入框还没建出来，Ctrl+V 就打进了
    /// **刚抢到前台的另一个标签页** —— 那是比"慢一点"严重得多的 bug
    /// （图粘到搜索引擎的搜索框里去了）。
    #[serde(default = "default_true")]
    pub img_ai_first: bool,
    /// 多选引擎时还要不要**自动按键**（r76）。
    ///
    /// 用户原话：「如果同时勾选了多个识图网址，那么软件自己按快捷键的功能就默认
    /// 关闭。」
    ///
    /// 默认 **true**：勾了多家就自动关掉按键。理由同上一条 —— 好几个标签页
    /// 同时打开时前台归属不确定，盲发按键会把图粘到错误的页面。这个开关只是
    /// 让"老用户想恢复旧行为"时有一条路（关掉它 = 任何时候都尝试按键）。
    #[serde(default = "default_true")]
    pub img_ai_auto_off_on_multi: bool,
    // ---------------- r56：更多引擎面板的「最近使用」 ----------------
    /// 最近用过的引擎（最新在最后）。点面板里那颗格子时往里记一笔。
    ///
    /// 用户原话：「通过横条点击更多引擎展现出来的页面，再添加一个最近使用的一栏，
    /// 这一栏就默认显示，它显示在已经陈列出来的所有引擎的最上面，并且标记好是最近
    /// 使用，在设置当中可以选择最多呈现最近使用的 5 个、10 个、15 个或者 20 个。」
    ///
    /// 只存**引擎名**（和 bar_list / custom_engines 一个口径，引擎名就是主键）。
    /// 列表本身会**无限增长**（每点一次记一笔），真正展示时按
    /// `recent_max` 截断 —— 上限见那个字段。清理：列表里出现过、但配置里
    /// 已经没有的引擎（用户删了它）会在读进来时被剔掉，见 `normalize_recent`。
    #[serde(default)]
    pub recent_engines: Vec<String>,
    /// 「最近使用」一栏最多摆几个：5 / 10 / 15 / 20，默认 10。
    ///
    /// 为什么默认 10：再多就把"最近使用"变成"又一张全表"，那它就失去了
    /// "最近"的意义（用户要的是"刚才那几颗在哪"，不是"所有引擎按时间排"）。
    #[serde(default = "default_recent_max")]
    pub recent_max: usize,

    /* ---------------- v1.5.13：界面语言 ---------------- */
    /// 界面语言：`"zh"`（简体中文，默认）/ `"en"`（English）。
    ///
    /// 用户 2026-10-26 的要求：设置里提供简体中文与英文两种，切换后界面文案
    /// 完整替换并**持久化生效**。所以它是一个普通的配置项 —— 跟着备份走，
    /// 换机器恢复之后语言也还在。
    ///
    /// ⚠ 只有这两个值。读进来先过 [`normalize_ui_lang`]，脏值一律落回 `zh`
    ///   （界面找不到字典时退回中文，绝不能变成"满屏英文 key"）。
    #[serde(default = "default_ui_lang")]
    pub ui_lang: String,

    /* ---------------- v1.5.13：启动密码 ---------------- */
    /// 启动密码的 **Argon2id 哈希**（PHC 字符串，形如
    /// `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`）。空串 = **没启用**。
    ///
    /// # 为什么存哈希，并且和备份密码**完全分开**
    ///
    /// 用户明确要求：「启动密码为独立密码，与备份密码互不相同、互不影响」。
    /// 所以它是**另一个字段、另一套校验**，改一个绝不碰另一个：
    ///   · 备份密码（`backup_password`）必须原文留着 —— 它要拿去派生加密密钥；
    ///   · 启动密码只需要"对不对"，没有任何理由留原文，所以只存 Argon2id 哈希。
    ///
    /// 即使 config.json 被整个拿走，哈希也不能反推出密码；而 config.json 本身
    /// 还是 DPAPI + 机器绑定的信封（见 crypto.rs），两层是独立的。
    #[serde(default)]
    pub startup_password_hash: String,
}

/// 默认界面语言：简体中文。
fn default_ui_lang() -> String {
    "zh".to_string()
}

/// 界面语言归一化：只认 `"zh"` / `"en"`，别的一律当 `"zh"`。
///
/// 兼容几种常见写法（`zh-CN`、`en-US`、`ZH`、`English`），因为它们很容易
/// 从系统语言 / 手改配置里混进来。
pub fn normalize_ui_lang(raw: &str) -> String {
    let s = raw.trim().to_ascii_lowercase();
    if s.starts_with("en") || s == "english" {
        "en".to_string()
    } else {
        "zh".to_string()
    }
}

/// `recent_max` 的默认值：10 个。设置页给 5/10/15/20 四档。
fn default_recent_max() -> usize {
    10
}

fn default_grid_gap() -> u32 {
    8
}
fn default_grid_radius() -> u32 {
    12
}
fn default_grid_click() -> String {
    "auto".to_string()
}

fn default_grid_hotkey() -> String {
    /* v2.12.6：`ctrl+c` → `ctrl+shift+g`。
     *
     * 旧默认值是**系统复制**，按一下就冒网格页 —— 用户报的"干扰 Ctrl+C 正常复制"
     * 就是它。选 `ctrl+shift+g` 的理由：
     *   · G 好记（grid / 网格），和收藏夹、OCR 的保留键（ctrl+alt+o）不撞；
     *   · 带 Shift，不会和任何"单击字母键"的日常输入混到一起；
     *   · Chrome / 记事本里都不是常用键（Chrome 的 ctrl+shift+g 是"上一个查找结果"，
     *     只在查找框打开时才有效，正常浏览不会误触）。 */
    "ctrl+shift+g".to_string()
}
fn default_grid_rows() -> u32 {
    3
}
fn default_grid_cols() -> u32 {
    3
}
fn default_grid_cell_w() -> u32 {
    104
}
fn default_grid_cell_h() -> u32 {
    76
}

impl Default for Config {
    fn default() -> Self {
        Self {
            trigger_select: true,
            notify_feature: false,
        notify_quiet_migrated: true,
            notify_seconds: 3,
            trigger_copy: false,
            auto_start: false,
            icon_size: 30,
            alpha: 100,
            bar_dim_alpha: 45,
            bar_dim_delay_ms: default_dim_delay_ms(),
            // v2.23.131：玻璃/磨砂那批默认值随字段一起删了（见字段那边的注释）
            icon_style: "auto".to_string(),
            unify_icons: true,
            bar_padding: 5,
            item_radius: 9,
            // v2.23.66：默认「跟随页面」—— 看当前页面/软件的 UI 是深是浅，横条跟着换皮
            theme: "page".to_string(),
            theme_migrated: true,
            animations: true,
            shadow: false,
            anchor_at_mouse: false,
            bar_pos: default_bar_pos(),
            favorites: Vec::new(),
            fav_hotkey: String::new(),
            grid_hotkey: default_grid_hotkey(),
            hotkey_exclusive: true,
            grid_rows: default_grid_rows(),
            grid_cols: default_grid_cols(),
            grid_cell_w: default_grid_cell_w(),
            grid_cell_h: default_grid_cell_h(),
            grid_list: Vec::new(),
            grid_pages: Vec::new(),
            grid_default_page: String::new(),
            grid_app_pages: Vec::new(),
            grid_gap: default_grid_gap(),
            grid_radius: default_grid_radius(),
            grid_show_label: true,
            grid_item_style: std::collections::BTreeMap::new(),
            grid_enable: true,
            grid_click: default_grid_click(),
            grid_allow_add: true,
            grid_seeded: false,
            backup_password: String::new(),
            fav_panel_sizes: std::collections::BTreeMap::new(),
            pick_size: Vec::new(),
            auto_elevate: true,
            delay_ms: 0,
            bar_idle_sec: default_bar_idle_sec(),
            bar_away_px: default_bar_away_px(),
            /* ⚠ v2.23.10：**三处默认值必须一致**。
             *
             * 之前这里是 `!QS_LITE_PORTABLE`（本仓库的构建开关是 true → 默认 false），
             * 而 serde 字段级写的是 `default_true`、前端 `SWITCH_DEFAULT` 也是 true。
             * 于是同一个开关在两种装机上行为相反：
             *   · 全新配置（走 `Config::default()`）→ **关** → 没选中文字也弹空横条；
             *   · 老配置（缺这个键，走 serde default）→ **开** → 不弹。
             * 用户报的"没选中文字也弹横条"里，有一部分就是这么来的。
             *
             * 统一成 **true**：和帮助文字（「没取到文字就不弹（默认开）」）、
             * 和前端开关的初值、和 serde 默认都对得上。 */
            bar_need_text: true,
        fav_quick_show: true,
            fav_quick_migrated: true,
            bar_trigger_mode: default_bar_trigger_mode(),
            // 框选后是否停下给调整/换用途 —— 默认关：框完立刻执行打开的那个功能
            region_adjust: false,
            region_last_action: String::new(),
            filter_mode: "off".to_string(),
            filter_list: Vec::new(),
            ocr_enable: true,
            ocr_key: String::new(),
            ocr_secret: String::new(),
            ocr_lang: "CHN_ENG".to_string(),
            ocr_accurate: false,
            /* v3.0.1：默认引擎固定 **`windows`（本地离线）**，不再按构建二选一。
             *
             * 原来的写法是「跟构建开关走」：测试版给 `windows`、正式版给 `baidu` ——
             * 也就是说**对外发布的版本**默认走百度（在线、按量计费）。三个理由改掉：
             *   ① 新装用户**没有百度 Key**，默认选一家没配密钥的引擎，第一次点 OCR
             *      就是一个失败提示 —— 而"能不能用"是这类工具的第一印象；
             *   ② 就算他后来配了 Key，默认值已经在**悄悄消耗额度**（按量计费，
             *      README 里"避免误耗额度"这句承诺也就假了）；
             *   ③ Win10/11 自带 Windows OCR，离线、免费、最快，README 的功能表
             *      和 `ocr_engines::ENGINES`（`windows` 就是第 0 条）本来都把它放首位。
             *
             * 老用户不受影响：`Config` 是 `#[serde(default)]`，只有**缺这个键**的
             * 配置才会落到这里的初值；文件里存了 `ocr_engine` 就以文件为准。
             * `sanitize` 也不会覆盖一个能在 `ENGINES` 里找到的 id。 */
            ocr_engine: "windows".to_string(),
            ocr_parallel: false,
            ocr_multi: Vec::new(),
            ocr_stay_default: true,
            ocr_clean_garbage: false,
            ocr_clean_space: "smart".to_string(),
            ocr_clean_width: false,
            ocr_clean_unwrap: false,
            ocr_keys: HashMap::new(),
            ocr_secrets: HashMap::new(),
            ocr_bases: HashMap::new(),
            ocr_models: HashMap::new(),
            trans_enable: true,
            trans_add_to_bar: true,
            trans_bar_migrated: true,
            trans_engine: "siliconflow".to_string(),
            trans_multi: Vec::new(),
            trans_keys: HashMap::new(),
            trans_models: HashMap::new(),
            trans_bases: HashMap::new(),
            trans_secrets: HashMap::new(),
            trans_target: crate::trans::DEFAULT_TARGET.to_string(),
            bar_list: DEFAULT_BAR.iter().map(|s| s.to_string()).collect(),
            bar_app_items: Vec::new(),
            sep_style: "line".to_string(),
            custom_engines: Vec::new(),
            apps: Vec::new(),
        apps_builtin_seeded: false,
            shortcuts: Vec::new(),
            overrides: HashMap::new(),
            url_overrides: HashMap::new(),
            ai_suffix: DEFAULT_AI_SUFFIX.to_string(),
            ai_suffixes: HashMap::new(),
            ai_copy_prompt: true,
            webdav_url: String::new(),
            webdav_user: String::new(),
            webdav_pass: String::new(),
            webdav_on_start: false,
            webdav_on_exit: false,
            auto_update: true,
            github_token: String::new(),
            ocr_win_w: 0,
            ocr_win_h: 0,
            backup_dir: String::new(),
            last_engine: None,
            // r54 识图：默认开着、默认勾「框选完直接出结果」的两家、
            // 默认引擎 = Yandex（r70 起；r72 必应/搜狗/360 出册，见 imgsearch.rs）
            img_enable: true,
            /* r80 AI 抠图：默认**关**（见字段上的取舍说明）。
             * 模型选择留空 = 还没选过，运行时会落到 `aimodels::default_id()`。 */
            ai_matting_enable: false,
            ai_matting_model: String::new(),
            ai_model_dir: String::new(),
            img_default_engine: imgsearch::DEFAULT_ENGINE.to_string(),
            img_engines: imgsearch::DEFAULT_ENGINES.iter().map(|s| s.to_string()).collect(),
            img_add_to_bar: true,
            img_keep_clip: false,
            img_public_url: String::new(),
            // r76：AI 识图的按键时序 + AI 优先 + 多家自动关按键
            img_ai_paste_delay: default_ai_paste_delay(),
            img_ai_enter_delay: default_ai_enter_delay(),
            img_ai_first: true,
            img_ai_auto_off_on_multi: true,
            recent_engines: Vec::new(),
            recent_max: default_recent_max(),
            ui_lang: default_ui_lang(),
            startup_password_hash: String::new(),
        }
    }
}

/// OCR 结果窗口的默认尺寸（逻辑像素）。用户没拖过窗口时用它。
pub const OCR_WIN_DEFAULT_W: f64 = 760.0;
pub const OCR_WIN_DEFAULT_H: f64 = 620.0;

/// OCR 窗口允许的尺寸区间。夹一下是为了防止配置被手改成一个荒唐的值
/// （比如 0 或者 100000），那样窗口会小到看不见或大到超出屏幕。
pub const OCR_WIN_MIN_W: f64 = 480.0;
pub const OCR_WIN_MIN_H: f64 = 320.0;
pub const OCR_WIN_MAX_W: f64 = 4000.0;
pub const OCR_WIN_MAX_H: f64 = 3000.0;

/// 把配置里记的 OCR 窗口尺寸换算成可用的 (宽, 高)。
/// 没记录过（0）或者值不合理时，回落到默认尺寸。
pub fn ocr_window_size(cfg: &Config) -> (f64, f64) {
    let w = cfg.ocr_win_w as f64;
    let h = cfg.ocr_win_h as f64;
    let ok = (OCR_WIN_MIN_W..=OCR_WIN_MAX_W).contains(&w)
        && (OCR_WIN_MIN_H..=OCR_WIN_MAX_H).contains(&h);
    if ok {
        (w, h)
    } else {
        (OCR_WIN_DEFAULT_W, OCR_WIN_DEFAULT_H)
    }
}

/* ══════════════════════════════════════════════════════════════════════
 * v1.4.0：便携数据目录
 *
 * 用户要求（原话）：「这个软件的所有数据都要保存在软件所在的文件夹当中，
 *   命名为 Quick Achieve data，所有备份的文件也要备份在这个文件夹里面，
 *   文件夹的名字叫做 quickachieve back」。
 *
 * 默认布局：
 *   `<exe 所在目录>\Quick Achieve data\`   配置 / 图标 / 日志 / AI 模型
 *   `<exe 所在目录>\Quick Achieve back\`    所有备份（滚动 + 立即备份 + 快照）
 *
 * `data_dir()` 的三条优先级：
 *   ① `QS_DATA_DIR` 环境变量 —— 测试 / 调试 / 用户想自己指定；
 *   ② 便携目录 —— 能建、能写就用（正常安装走这条）；
 *   ③ `%APPDATA%\QuickAchieve` —— exe 落在 Program Files 这类只读位置时兜底。
 *
 * ⚠ 只有"生产 + 没设环境变量"这条分支才缓存（`OnceLock`）。
 *   `QS_DATA_DIR` 是进程级环境变量，测试里每条都改它 —— 缓存了就会串味，
 *   这正是 2026-10-22 那次"测试把用户配置洗成默认值"的同款隐患。
 * ══════════════════════════════════════════════════════════════════════ */

/// 便携数据目录名（exe 旁边）。
pub const DATA_DIR_NAME: &str = "Quick Achieve data";
/// 备份目录名（exe 旁边）。
pub const BACKUP_DIR_NAME: &str = "Quick Achieve back";

/* ────────────────────────── 更名兼容（v2.15.0） ──────────────────────────
 *
 * 软件在 v2.14.1 之前叫 **Quick Search**，目录名 / 备份后缀都是那套名字。
 * 改名之后老用户升级上来，如果直接按新名字找，看到的就是"设置全没了、
 * 备份也没了" —— 那是比不更名严重得多的事故。
 *
 * 所以这里留一份老名字，并且只做**一次**就地改名（同盘 rename 是瞬时的，
 * 不产生副本、也不会多占一倍空间）；万一改名失败（跨盘挂载、权限问题），
 * 就直接继续用老目录，功能不受影响。 */
/// 更名前的数据目录名。
pub const LEGACY_DATA_DIR_NAME: &str = "Quick search data";
/// 更名前的备份目录名。
pub const LEGACY_BACKUP_DIR_NAME: &str = "QuickSearch back";
/// 更名前的 `%APPDATA%` 子目录名。
pub const LEGACY_APP_DIR: &str = "QuickSearch";
/// 备份文件后缀（写一律用它）。
pub const BACKUP_EXT: &str = ".QuickAchieve";
/// 更名前用的后缀。**只读兼容**：老备份照常列出、能恢复、参与裁剪。
pub const LEGACY_BACKUP_EXT: &str = ".QuickSearch";

/// 名字是不是「配置备份」的形态（以 `)` + 备份后缀结尾，新旧都认）。
///
/// 单独抽出来是因为有三处判据（滚动备份 / 立即备份 / 恢复前快照）都要认它；
/// 只改一处、漏一处，表现就是"老备份在列表里看不见"或"裁剪永远清不掉"。
pub fn backup_name_has_ext(name: &str) -> bool {
    name.ends_with(&format!("){BACKUP_EXT}")) || name.ends_with(&format!("){LEGACY_BACKUP_EXT}"))
}

/// 可执行文件所在目录 —— 便携模式的一切都挂在它下面。
///
/// 取不到（理论上不会）就退回当前工作目录，宁可写错地方也不要 panic：
/// 这个函数在启动最早期就会被调用。
pub fn exe_dir() -> PathBuf {
    static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|x| x.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    })
    .clone()
}

/// `<exe>\Quick Achieve data`（不管存不存在）。
///
/// 更名兼容：老名字（`Quick search data`）还在、新名字还没建出来时，先就地改名。
pub fn portable_data_dir() -> PathBuf {
    portable_dir_adopted(DATA_DIR_NAME, LEGACY_DATA_DIR_NAME)
}

/// `<exe>\Quick Achieve back`（不管存不存在）。同样带一次性地名兼容。
pub fn portable_backup_dir() -> PathBuf {
    portable_dir_adopted(BACKUP_DIR_NAME, LEGACY_BACKUP_DIR_NAME)
}

/// 「新名字目录还没有、老名字目录在」→ 就地改名；改名失败就**继续用老目录**。
///
/// 为什么失败时返回老路径而不是新路径：新路径是空的，返回它等于让用户
/// 面对一份全新的配置（密钥、备份、图标全"消失"）。宁可先用老目录跑着，
/// 也不能让升级把数据变成孤儿。
fn portable_dir_adopted(new_name: &str, old_name: &str) -> PathBuf {
    let base = exe_dir();
    let new = base.join(new_name);
    let old = base.join(old_name);
    if !new.exists() && old.exists() {
        match std::fs::rename(&old, &new) {
            Ok(_) => push_dir_note(format!(
                "rename: 目录已更名 {} → {}",
                old.display(),
                new.display()
            )),
            Err(e) => {
                push_dir_note(format!(
                    "rename: {} → {} 失败（{e}）—— 继续使用老目录，数据不受影响",
                    old.display(),
                    new.display()
                ));
                return old;
            }
        }
    }
    new
}

/// 目录能不能建出来、能不能写 —— 便携模式的准入判据。
///
/// 为什么要真写一个探针文件：`create_dir_all` 成功不代表能写（只读介质、
/// 杀软拦截、组策略只给"列出"权限都会这样）。写一次再删，最可靠。
fn ensure_writable(dir: &std::path::Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".qs-write-probe");
    let ok = std::fs::write(&probe, b"1").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// 测试专用：一个进程级临时目录（**永远不碰真实目录**）。
///
/// 2026-10-22 的事故就是测试写到了真实 `%APPDATA%`。现在测试二进制连
/// "便携目录"这条路都走不到 —— 就算某条测试忘了设 `QS_DATA_DIR`，
/// 也只会在临时目录里乱写。
#[cfg(test)]
fn test_scratch_dir() -> PathBuf {
    static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let p = std::env::temp_dir().join(format!("qs-test-data-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&p);
        p
    })
    .clone()
}

/* ══════════════════════════════════════════════════════════════════════
 * v2.23.118：默认「单 EXE 模式」—— 运行时数据放 %APPDATA%，exe 旁边只有 exe
 *
 * 用户原话：「我只想 QuickAchieve 只保留一个单 exe 文件……不会另外生成文件夹」。
 *
 * 硬约束：WebView2（Chromium 内核）**必须**有一个磁盘上的用户数据目录，
 * 放不了内存；程序本身也要存配置 / 日志 / 备份。所以能做的是"搬家"：
 *
 *   · **默认（单 EXE 模式）**：
 *       `%APPDATA%\QuickAchieve\`       配置 / 图标 / 日志 / WebView2 缓存
 *       `%APPDATA%\QuickAchieve\back\`  备份
 *   · **便携模式**：exe 旁边放一个 `portable.flag` →
 *       `Quick Achieve data\` + `Quick Achieve back\`（拷走整个文件夹就能换机）
 *
 * 老用户（exe 旁边已经有 `Quick Achieve data\config.json`）第一次跑新版时
 * **自动迁移**：先复制、逐项校验（config 大小 / 图标与备份的文件数与大小），
 * 全部对得上才删旧目录；任何一步不对就继续用旧目录，数据一个字节都不动。
 * ══════════════════════════════════════════════════════════════════════ */

/// 便携模式标记文件（放在 exe 旁边）。存在 = 数据跟 exe 走。
#[cfg_attr(test, allow(dead_code))]
pub const PORTABLE_FLAG: &str = "portable.flag";

/// exe 旁边的便携标记路径。
#[cfg_attr(test, allow(dead_code))]
pub fn portable_flag_path() -> PathBuf {
    exe_dir().join(PORTABLE_FLAG)
}

/// 这次运行用的是哪种存储方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, allow(dead_code))]
pub enum Storage {
    /// exe 旁边（`Quick Achieve data` + `Quick Achieve back`）。
    Portable,
    /// `%APPDATA%\QuickAchieve`（默认：exe 旁边只有一个 exe）。
    AppData,
    /// `QS_DATA_DIR` 指定的目录（测试 / 调试 / 用户自定义）。
    Custom,
}

static STORAGE: std::sync::OnceLock<Storage> = std::sync::OnceLock::new();

/// `data_dir()` 解析过程中产生的说明（**不能在那里直接写日志**）。
///
/// 为什么不能直接 `win::log`：`win::log` 的开关判定会回头调 `data_dir()`，
/// 而那时 `OnceLock` 正在初始化 —— 同一个线程二次进入就是死锁
/// （老代码在"便携目录不可写"那条分支里就有这个隐患）。先攒起来，
/// 等 `data_dir()` 定下来之后由 `main` 调 [`take_data_dir_notes`] 补写。
static DIR_NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn push_dir_note(msg: String) {
    if let Ok(mut g) = DIR_NOTES.lock() {
        g.push(msg);
    }
}

/// 取走 `data_dir()` 解析期间攒下的说明（每条一行日志）。
pub fn take_data_dir_notes() -> Vec<String> {
    DIR_NOTES
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
}

/// 当前的存储方式。
pub fn storage_mode() -> Storage {
    #[cfg(test)]
    {
        Storage::Custom
    }
    #[cfg(not(test))]
    {
        if let Some(s) = STORAGE.get() {
            return *s;
        }
        let _ = data_dir(); // 触发解析（里面会 set）
        STORAGE.get().copied().unwrap_or(Storage::AppData)
    }
}

/// 便携模式（数据跟 exe 走）。
pub fn portable_mode() -> bool {
    storage_mode() == Storage::Portable
}

/// `%APPDATA%\QuickAchieve`（拿不到 APPDATA 时退回 exe 旁边，至少能跑）。
#[cfg_attr(test, allow(dead_code))]
fn appdata_data_dir() -> PathBuf {
    match std::env::var("APPDATA") {
        Ok(base) if !base.trim().is_empty() => PathBuf::from(base).join(APP_DIR),
        _ => {
            let p = portable_data_dir();
            let _ = std::fs::create_dir_all(&p);
            p
        }
    }
}

/// 递归复制目录，返回复制的文件数。
fn copy_tree(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<u64> {
    let mut n = 0u64;
    std::fs::create_dir_all(dst)?;
    for ent in std::fs::read_dir(src)? {
        let ent = ent?;
        let from = ent.path();
        let to = dst.join(ent.file_name());
        if from.is_dir() {
            n += copy_tree(&from, &to)?;
        } else if from.is_file() {
            std::fs::copy(&from, &to).map_err(|e| {
                std::io::Error::new(
                    e.kind(),
                    format!("{} → {}：{e}", from.display(), to.display()),
                )
            })?;
            n += 1;
        }
    }
    Ok(n)
}

/// 逐文件核对"副本和原件大小一致"（目录结构也要对得上）。
fn tree_same(src: &std::path::Path, dst: &std::path::Path) -> bool {
    let Ok(rd) = std::fs::read_dir(src) else {
        return false;
    };
    for ent in rd.flatten() {
        let from = ent.path();
        let to = dst.join(ent.file_name());
        if from.is_dir() {
            if !to.is_dir() || !tree_same(&from, &to) {
                return false;
            }
        } else if from.is_file() {
            let a = std::fs::metadata(&from).map(|m| m.len());
            let b = std::fs::metadata(&to).map(|m| m.len());
            if a.is_err() || a.ok() != b.ok() {
                return false;
            }
        }
    }
    true
}

/// 把 exe 旁边的便携安装搬到 `%APPDATA%\QuickAchieve`。
///
/// 顺序是「**先复制、再校验、最后才删**」：
///   · 复制：配置 / 图标 / 日志 / 各种标记文件 + 备份目录；
///   · 校验：`config.json` 存在且大小一致、图标目录逐文件大小一致、备份逐文件一致；
///   · 只有校验全过，才删旧目录（删不掉也只是留个文件夹，不报错）。
fn migrate_portable_install(
    portable_data: &std::path::Path,
    src_backup: &std::path::Path,
    appdata: &std::path::Path,
) -> Result<String, String> {
    let _ = std::fs::create_dir_all(appdata);
    let files = copy_tree(portable_data, appdata)
        .map_err(|e| format!("复制数据目录失败：{e}"))?;
    let cfg_ok = portable_data
        .join("config.json")
        .metadata()
        .map(|m| m.len())
        .ok()
        .zip(appdata.join("config.json").metadata().map(|m| m.len()).ok())
        .map(|(a, b)| a == b)
        .unwrap_or(false);
    if !cfg_ok {
        return Err("复制后 config.json 缺失或大小不一致".to_string());
    }
    let icons_ok = match portable_data.join("icons").is_dir() {
        true => tree_same(&portable_data.join("icons"), &appdata.join("icons")),
        false => true,
    };
    if !icons_ok {
        return Err("图标目录校验没通过".to_string());
    }
    let mut backup_files = 0u64;
    if src_backup.is_dir() {
        let dst_back = appdata.join("back");
        backup_files = copy_tree(src_backup, &dst_back)
            .map_err(|e| format!("复制备份目录失败：{e}"))?;
        if !tree_same(src_backup, &dst_back) {
            return Err("备份目录校验没通过".to_string());
        }
    }
    /* 校验全过 —— 现在才删旧目录（删不掉不算失败：数据已经在 AppData 里了）。 */
    let mut old_left = Vec::new();
    for d in [portable_data.to_path_buf(), src_backup.to_path_buf()] {
        if d.exists() && std::fs::remove_dir_all(&d).is_err() {
            old_left.push(d.display().to_string());
        }
    }
    let mut msg = format!(
        "已迁移到单 EXE 模式：{}（{files} 个文件，备份 {backup_files} 份）",
        appdata.display()
    );
    if !old_left.is_empty() {
        msg.push_str(&format!(
            "；旧目录删不掉（可能被占用），可手工删除：{}",
            old_left.join("、")
        ));
    }
    Ok(msg)
}

pub fn data_dir() -> PathBuf {
    // ① 显式覆盖（测试、调试、以及"我想把数据放别处"的用户）
    if let Ok(d) = std::env::var("QS_DATA_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            let _ = STORAGE.set(Storage::Custom);
            return PathBuf::from(d);
        }
    }
    // ② 测试二进制绝不落到真实目录
    #[cfg(test)]
    {
        test_scratch_dir()
    }
    // ③ 生产：默认 %APPDATA%（单 EXE 模式）；exe 旁边有 portable.flag 才便携
    #[cfg(not(test))]
    {
        static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        C.get_or_init(|| {
            let portable = portable_data_dir();
            /* 备份目录也在这里"摸一下"：它的改名是懒加载的（点备份才计算路径），
             * 不主动碰的话，用户升级后目录里会同时躺着 `Quick Achieve back` 和
             * 更名前的 `QuickSearch back`，看起来像"没迁干净"。这一步只算路径
             * + 改名，不会创建任何文件。 */
            let _ = portable_backup_dir();

            if portable_flag_path().exists() {
                if ensure_writable(&portable) {
                    let _ = STORAGE.set(Storage::Portable);
                    push_dir_note(format!(
                        "config: 检测到 {PORTABLE_FLAG}，使用便携模式（{}）",
                        portable.display()
                    ));
                    return portable;
                }
                push_dir_note(format!(
                    "config: 检测到 {PORTABLE_FLAG}，但 exe 旁边的数据目录不可写 —— 改用 %APPDATA%"
                ));
            } else if portable.join("config.json").is_file() {
                /* 老用户：exe 旁边有数据 → 迁到 %APPDATA%。 */
                let appdata = appdata_data_dir();
                if appdata.join("config.json").exists() {
                    push_dir_note(format!(
                        "config: exe 旁边和 %APPDATA% 都有配置；这次用 %APPDATA%（旧目录 {} 可手工删）",
                        portable.display()
                    ));
                } else {
                    match migrate_portable_install(&portable, &portable_backup_dir(), &appdata) {
                        Ok(n) => push_dir_note(format!("config: {n}")),
                        Err(e) => {
                            push_dir_note(format!(
                                "config: 迁移到 %APPDATA% 失败（{e}）—— 继续用 exe 旁边的数据目录，数据未改动"
                            ));
                            let _ = STORAGE.set(Storage::Portable);
                            return portable;
                        }
                    }
                }
            }

            let appdata = appdata_data_dir();
            let _ = std::fs::create_dir_all(&appdata);
            let _ = STORAGE.set(Storage::AppData);
            appdata
        })
        .clone()
    }
}

/// 临时 WebView2 目录的名字前缀（`%TEMP%\QuickAchieve-WebView2-<pid>`）。
const WEBVIEW_TMP_PREFIX: &str = "QuickAchieve-WebView2-";

/// 判断 `p` 是不是我们自己建的临时 WebView2 缓存目录。
///
/// # 为什么需要这个函数（v3.0.1）
///
/// `--clean-webview <dir>` 分支会**递归删目录**（`remove_dir_all`），而 `<dir>`
/// 来自命令行 —— 也就是说"传什么删什么"。这个助手进程是我们自己拉起来的，
/// 但命令行参数不是可信边界：快捷方式被改一下、或者别有用心的程序按这个名字
/// 起一个进程，就能拿它当"任意目录删除器"用。
///
/// 所以删之前必须先证明"这确实是我们建的临时缓存目录"，判据两条缺一不可：
///   ① **父目录**是 `%TEMP%`（canonicalize 后比，防 `..\` 与符号链接穿越）
///   ② 目录名以 `WEBVIEW_TMP_PREFIX` 开头
///
/// 同一个判据也被 `sweep_stale_webview_dirs` 用 —— 两处共用一个函数，
/// 免得将来改前缀/改位置时只改了一边（判据漂移 = 一边能删一边不能删）。
pub(crate) fn is_webview_tmp_dir(p: &std::path::Path) -> bool {
    // canonicalize 会解析 `..` 和符号链接；路径不存在时直接判假（没什么可删的）
    let Ok(real) = p.canonicalize() else {
        return false;
    };
    let Ok(temp) = std::env::temp_dir().canonicalize() else {
        return false;
    };
    // 父目录必须**正好**是 %TEMP%：`%TEMP%\QuickAchieve-WebView2-1\..\..\Windows`
    // 这类穿越在 canonicalize 之后父目录就不再是 %TEMP% 了
    if real.parent() != Some(temp.as_path()) {
        return false;
    }
    let Some(name) = real.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    // 前缀之后必须还有内容（`QuickAchieve-WebView2-` 本身不是合法目录名）
    name.starts_with(WEBVIEW_TMP_PREFIX) && name.len() > WEBVIEW_TMP_PREFIX.len()
}

/// 本次运行用的临时缓存目录（`persist` / 自定义模式下为 `None`）。
static EPHEMERAL_WEBVIEW: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// WebView2 的用户数据目录（缓存 / GPU 着色器 / localStorage）。
///
/// # 位置（v2.23.119 起）
///
/// * **默认：`%TEMP%\QuickAchieve-WebView2-<pid>`，退出即删。**
///   磁盘上不再长期留一份几十 MB 的 Chromium 缓存；持久数据只剩
///   `%APPDATA%\QuickAchieve` 里的配置 / 图标 / 日志 / 备份（几 MB）。
///   代价：每次启动缓存重建（首个窗口慢 1~2 秒），localStorage 不保留。
/// * `QS_WEBVIEW_CACHE=persist` → `<数据目录>\WebView2`（启动更快，占几十 MB）。
/// * `QS_WEBVIEW_CACHE_DIR=<目录>` → 用指定目录（调试 / 想放别处）。
///
/// 顺带把旧版本留在 exe 旁边的 `<exe>.WebView2`（以及 `*.old-*.WebView2`）
/// 和以前放在数据目录下的 `WebView2` 都清掉 —— 那时还没建任何 WebView，删得掉。
pub fn webview_data_dir() -> PathBuf {
    static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        /* ① 显式指定目录（调试 / 想放别处） */
        /* ⚠ v3.0.6（M1）：调试钩子。它能把 WebView2 的用户数据目录指到任意
         * 位置 —— 那里面是浏览器 profile，攻击者预先放一份就能影响渲染环境。
         * 收进逃生口门：release 下恒为 None，永远用默认目录。 */
        if let Some(d) = crate::win::test_escape_hatch("QS_WEBVIEW_CACHE_DIR") {
            let d = d.trim();
            if !d.is_empty() {
                let p = PathBuf::from(d);
                let _ = std::fs::create_dir_all(&p);
                let _ = EPHEMERAL_WEBVIEW.set(None);
                return p;
            }
        }
        /* ② 想保留缓存（启动更快）：QS_WEBVIEW_CACHE=persist
         *
         * v3.0.6：改走逃生口门。原来裸读 `std::env::var` —— 任何人只要能注入
         * 环境变量，就能把 WebView2 缓存目录从「%TEMP% 下退出即删」改成「长期
         * 留在 data_dir 里」。缓存里是 Chromium 的 HTTP 缓存 / localStorage，
         * 长期落盘等于给敏感数据多留一份拷贝。release 下恒不生效。 */
        if crate::win::test_escape_hatch("QS_WEBVIEW_CACHE")
            .map(|v| v.eq_ignore_ascii_case("persist"))
            .unwrap_or(false)
        {
            let p = data_dir().join("WebView2");
            let _ = std::fs::create_dir_all(&p);
            cleanup_legacy_webview_dirs();
            let _ = EPHEMERAL_WEBVIEW.set(None);
            return p;
        }
        /* ③ 默认：%TEMP% 下的临时目录，退出即删。
         *
         * 这样磁盘上就不会长期留一份几十 MB 的 Chromium 缓存 ——
         * 持久数据只剩配置 / 图标 / 日志 / 备份（几 MB）。
         * 代价：每次启动缓存重建（首个窗口慢 1~2 秒），
         *       localStorage（设置页搜索历史）不保留。 */
        cleanup_legacy_webview_dirs();
        /* 旧版本把缓存放在数据目录下 —— 那份现在没人用了，顺手删掉 */
        let stale_data = data_dir().join("WebView2");
        if stale_data.is_dir() {
            match std::fs::remove_dir_all(&stale_data) {
                Ok(_) => crate::win::log("wv2: 已删除数据目录下的旧缓存（现在改用临时目录）"),
                Err(e) => crate::win::log(&format!(
                    "wv2: 数据目录下的旧缓存删不掉（{e}）—— 下次启动再试"
                )),
            }
        }
        /* 清残骸放到后台：删几十 MB 的旧缓存可能上百毫秒，
         * 不该挡在第一个窗口建起来之前。 */
        std::thread::spawn(sweep_stale_webview_dirs);
        /* 目录名带 PID：① 新实例永远不会撞上旧实例的目录（退出清理助手可以放心删）；
         * ② 崩溃留下的残骸下次启动由 `sweep_stale_webview_dirs` 统一清掉。 */
        let p = std::env::temp_dir().join(format!("{WEBVIEW_TMP_PREFIX}{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p); // PID 复用：先清掉同名残骸
        if std::fs::create_dir_all(&p).is_err() {
            /* TEMP 不可写（极端情况）→ 退回数据目录，别让程序起不来 */
            let fb = data_dir().join("WebView2");
            let _ = std::fs::create_dir_all(&fb);
            let _ = EPHEMERAL_WEBVIEW.set(None);
            return fb;
        }
        let _ = EPHEMERAL_WEBVIEW.set(Some(p.clone()));
        p
    })
    .clone()
}

/// 本次运行用的临时 WebView2 目录；`persist` / 自定义模式，或还没初始化时为 `None`。
///
/// 刻意**不**触发 `webview_data_dir()`：退出清理时如果目录压根没建过，
/// 就不该为了删它而先建一个。
pub fn ephemeral_webview_dir() -> Option<PathBuf> {
    EPHEMERAL_WEBVIEW.get().cloned().flatten()
}

/// **退出时**清掉临时缓存。
///
/// 直接删常常会失败：WebView2 的 `msedgewebview2.exe` 子进程还占着文件。
/// 所以先试一次，删不掉就把自己再拉起来一份（`--clean-webview <目录> --parent-pid <pid>`），
/// 让那个小助手**等主进程真的退出**之后再删 —— 它不建窗口、不读配置、不写日志。
pub fn cleanup_ephemeral_webview_on_exit() {
    let Some(p) = ephemeral_webview_dir() else {
        return;
    };
    if !p.is_dir() {
        return;
    }
    if std::fs::remove_dir_all(&p).is_ok() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new(exe)
        .arg("--clean-webview")
        .arg(&p)
        .arg("--parent-pid")
        .arg(std::process::id().to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// 清掉 `%TEMP%` 下以前运行遗留的 `QuickAchieve-WebView2-<pid>` 目录。
fn sweep_stale_webview_dirs() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let mine = format!("{WEBVIEW_TMP_PREFIX}{}", std::process::id());
    let mut removed = 0usize;
    for ent in rd.flatten() {
        let p = ent.path();
        let Some(n) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        // 判据统一走 `is_webview_tmp_dir`（和 `--clean-webview` 那条路同一个），
        // 这里只额外排除"本次自己正在用的"目录
        if n == mine || !is_webview_tmp_dir(&p) {
            continue;
        }
        if !p.is_dir() {
            continue;
        }
        if std::fs::remove_dir_all(&p).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        crate::win::log(&format!("wv2: 清掉 {removed} 个上次遗留的临时缓存目录"));
    }
}
/// 删掉 exe 旁边由旧版本留下的 WebView2 缓存目录。
fn cleanup_legacy_webview_dirs() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let Some(name) = exe.file_name().and_then(|s| s.to_str()) else {
        return;
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        let Some(n) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        // 当前 exe 的默认 UDF、以及「升级时改名留下」的那些
        let is_legacy = n == format!("{name}.WebView2")
            || (n.starts_with(&format!("{name}.old-")) && n.ends_with(".WebView2"));
        if !is_legacy {
            continue;
        }
        match std::fs::remove_dir_all(&p) {
            Ok(_) => crate::win::log(&format!(
                "wv2: 已清理旧的缓存目录 {}（现在统一放在数据目录下）",
                p.display()
            )),
            Err(e) => crate::win::log(&format!(
                "wv2: 旧缓存目录 {} 删不掉（{e}）—— 下次启动再试",
                p.display()
            )),
        }
    }
}


pub fn icons_dir() -> PathBuf {
    data_dir().join("icons")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

/* ══════════════════════════════════════════════════════════════════════
 * v1.4.0：老用户迁移（`%APPDATA%\QuickAchieve` → exe 旁边的便携目录）
 *
 * 顺序刻意是「**先搬、再校验、最后才删**」：
 *   1. 用老目录自己的钥匙读出老配置（可能是明文，也可能是密码/DPAPI 信封）；
 *   2. 写进新目录（`save_to` 顺手把主文件、备份、`backup.key` 全部换成加密形态）；
 *   3. 图标 / 模型整目录搬过去（同盘 rename 是瞬时的）；
 *   4. 老备份**逐个重新封装**后放进 `Quick Achieve back`（明文备份不能原样搬）；
 *   5. 回读新配置，和搬之前那份逐字节比一次；
 *   6. 只有 5 通过了，才删老目录 —— 用户要求「迁移成功后删掉整个旧目录」，
 *      但这条必须以"新目录真的能用"为前提，否则等于删库。
 *
 * ⚠ `log.txt` **不搬**：里面记着用户划过的文字（老版本没脱敏），
 *   搬过去就等于把明文用户数据带进了新目录。日志是诊断材料，不搬。
 * ══════════════════════════════════════════════════════════════════════ */

/// 从某个 `backup.key` 文件里读出备份密码（兼容 DPAPI 信封与老式明文）。
fn read_password_file(p: &std::path::Path) -> String {
    let Ok(s) = std::fs::read_to_string(p) else {
        return String::new();
    };
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    if crate::crypto::looks_dpapi(s) {
        return crate::crypto::decrypt_dpapi(s)
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
    }
    for line in s.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        return t.to_string();
    }
    String::new()
}

/// 目录递归复制（跨盘迁移时用；同盘优先走 rename）。
fn copy_dir_all(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let src = e.path();
        let dst = to.join(e.file_name());
        if src.is_dir() {
            copy_dir_all(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// 把一个目录搬到新位置：同盘 rename（瞬时、原子）；跨盘或目标已存在就逐文件复制。
fn move_dir(from: &std::path::Path, to: &std::path::Path) -> bool {
    if !from.is_dir() {
        return true;
    }
    if !to.exists() && std::fs::rename(from, to).is_ok() {
        return true;
    }
    copy_dir_all(from, to).is_ok()
}

/// 判断老目录里的一个文件是不是"配置/备份"（要搬走并重新封装的那些）。
fn is_config_family(name: &str) -> bool {
    name == "config.json"
        || name.starts_with("config(")
        || name.starts_with("config.auto(")
        || name.starts_with("config.before-")
        || name.starts_with("config.broken")
        || name.starts_with("config.wiped")
        || name.starts_with("config.json.bad-")
}

/// 老版本数据目录（`%APPDATA%\QuickAchieve`，更名前是 `%APPDATA%\QuickSearch`）。
///
/// 两个名字都看：更名前后装过安装版的用户，老配置可能躺在任一名字下面。
/// 新名字优先（更晚的版本写的），老名字兜底。
fn legacy_data_dir() -> Option<PathBuf> {
    let base = std::env::var("APPDATA").ok()?;
    for name in [APP_DIR, LEGACY_APP_DIR] {
        let p = PathBuf::from(&base).join(name);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// 便携测试版：把**上一次安装里用户自定义的图标**搬过来。
///
/// # 为什么需要这个（而不是整份配置迁移）
///
/// 用户报「优化版 OCR 图标不是我自定义的那个」。查下来根因是：原版显示的图标
/// 根本不在 `ui/data/icons/` —— 它在 **config 的 `overrides` 里**，值是 data URL
/// （比如 `@ocr` → 8 KB 的 PNG）。新装的便携版配置是空的，于是：
///   · OCR 按钮退回「OCR」文字徽标；
///   · 百度/Google/知乎/淘宝… 退回内置 png —— 和用户自己那几张不是同一张图。
///
/// 但**不能**把整份配置搬过来：那份配置里有真实的付费引擎 Key 和
/// `ocr_multi = [baidu,…]`，之前就是它把百度每日 500 次额度悄悄打满的。
///
/// 所以这里只做一件事：**只搬图标**（`overrides` + 对应图标文件），
/// 密钥、引擎、语言、快捷键一概不碰。
///
/// # 源目录怎么找
///
/// `%APPDATA%\\QuickAchieve`（安装版）优先；本项目的实际形态是便携版，
/// 所以再往 exe 的上一级 / 上两级找 `Quick Achieve data` —— 测试版就装在
/// `…\\myself\\测试\\` 下，原版数据在 `…\\myself\\Quick Achieve data`。
///
/// # 幂等
///
/// 搬完写一个 `.icons-imported` 标记文件。用户在设置页「恢复默认」把图标清掉
/// 之后，下次启动也不该被强行塞回去。
pub fn import_user_icons_if_needed() -> Option<String> {
    if cfg!(test) || !crate::QS_LITE_PORTABLE {
        return None;
    }
    // 显式指定数据目录（测试/调试）时不猜用户目录
    if std::env::var("QS_DATA_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return None;
    }
    let new_dir = data_dir();
    let marker = new_dir.join(".icons-imported");
    if marker.exists() {
        return None;
    }

    // ① 候选老数据目录
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(d) = legacy_data_dir() {
        cands.push(d);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for up in [1usize, 2] {
                let mut p = dir.to_path_buf();
                for _ in 0..up {
                    if let Some(x) = p.parent() {
                        p = x.to_path_buf();
                    }
                }
                cands.push(p.join(DATA_DIR_NAME));
                cands.push(p.join(APP_DIR));
                // 更名前的老目录也找一遍：万一就地改名失败（跨盘/权限），
                // 用户自定义的图标仍然能搬过来。
                cands.push(p.join(LEGACY_DATA_DIR_NAME));
                cands.push(p.join(LEGACY_APP_DIR));
            }
        }
    }

    for old_dir in cands {
        if old_dir == new_dir {
            continue;
        }
        let old_cfg = old_dir.join("config.json");
        if !old_cfg.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&old_cfg) else {
            continue;
        };
        let pw = read_password_file(&old_dir.join("backup.key"));
        let Ok(plain) = crate::crypto::unseal(&text, &pw) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&plain) else {
            continue;
        };
        let Some(ov) = v.get("overrides").and_then(|x| x.as_object()) else {
            continue;
        };
        if ov.is_empty() {
            continue;
        }

        // ② 图标文件（值若是文件名而非 data URL，就把文件也复制过来）
        let _ = std::fs::create_dir_all(icons_dir());
        let mut copied = 0usize;
        let mut merged: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        for (k, val) in ov {
            let Some(sv) = val.as_str() else { continue };
            if sv.starts_with("data:") {
                merged.insert(k.clone(), sv.to_string());
                continue;
            }
            // 文件名形态：必须能在老目录里找到，否则宁可不导入（不能让前端拿到死路径）
            let src = old_dir.join("icons").join(sv);
            if !src.is_file() {
                continue;
            }
            let dst = icons_dir().join(sv);
            if !dst.exists() {
                if std::fs::copy(&src, &dst).is_ok() {
                    copied += 1;
                } else {
                    continue;
                }
            }
            merged.insert(k.clone(), sv.to_string());
        }

        if merged.is_empty() {
            continue;
        }

        // ③ 并进当前配置（只动 overrides，别的一个字段都不碰）
        let mut c = load();
        for (k, val) in &merged {
            c.overrides.insert(k.clone(), val.clone());
        }
        save_to(&config_path(), &c);
        let _ = std::fs::write(&marker, b"1");
        crate::win::log(&format!(
            "icons: 从 {} 导入 {} 个自定义图标（另复制 {} 个图标文件）",
            old_dir.display(),
            merged.len(),
            copied
        ));
        return Some(format!("导入 {} 个自定义图标", merged.len()));
    }

    // 没找到可导入的源 —— 也写标记，避免每次启动都去翻一遍磁盘
    let _ = std::fs::create_dir_all(&new_dir);
    let _ = std::fs::write(&marker, b"1");
    None
}

/// 需要迁移就迁移。返回一句人话（进日志 / 托盘提示），没事可做返回 None。
///
/// 幂等：进程内只真跑一次（`OnceLock`），外部条件不满足就直接返回。
pub fn migrate_legacy_if_needed() -> Option<String> {
    static DONE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    DONE.get_or_init(migrate_legacy_inner).clone()
}

fn migrate_legacy_inner() -> Option<String> {
    // 测试、以及用户显式指定了数据目录 —— 都不碰真实目录
    if cfg!(test) {
        return None;
    }
    if std::env::var("QS_DATA_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return None;
    }
    let new_dir = data_dir();
    let old_dir = legacy_data_dir()?;
    if old_dir == new_dir {
        return None;
    }
    // 新目录已经有配置 = 已经迁移过（或本来就是便携安装）→ 不动老目录
    if config_path().exists() {
        return None;
    }
    let old_cfg_path = old_dir.join("config.json");
    if !old_cfg_path.exists() {
        return None;
    }

    /* ⚠ 先把日志开关搬过去，**再**打第一条日志。
     *
     * `win::log` 的开关是进程级 `OnceLock`（`log_on`），第一次判断时如果新目录
     * 里还没有 `log.on`，整个进程的日志就永久关闭 —— 迁移这种"一辈子一次、
     * 出事必须能查"的操作，不能连一行记录都留不下来（第一次实测就踩了）。 */
    let _ = std::fs::create_dir_all(&new_dir);
    if old_dir.join("log.on").exists() {
        let _ = std::fs::copy(old_dir.join("log.on"), new_dir.join("log.on"));
    }
    crate::win::log(&format!(
        "migrate: 开始从 {} 迁移到 {}",
        old_dir.display(),
        new_dir.display()
    ));    // ① 用老目录自己的钥匙读老配置
    let old_pw = read_password_file(&old_dir.join("backup.key"));
    let Ok(text) = std::fs::read_to_string(&old_cfg_path) else {
        crate::win::log("migrate: 老配置读不出来，放弃迁移（老数据原样保留）");
        return None;
    };
    let plain = match crate::crypto::unseal(&text, &old_pw) {
        Ok(p) => p,
        Err(e) => {
            crate::win::log(&format!(
                "migrate: 老配置解不开（{e}）—— 放弃迁移，老数据原样保留"
            ));
            return None;
        }
    };
    let Ok(cfg) = serde_json::from_str::<Config>(&plain) else {
        crate::win::log("migrate: 老配置不是有效 JSON —— 放弃迁移");
        return None;
    };
    /* 期望值用 `sanitize(cfg)`：`load_from` 读回来会过一遍 sanitize，
     * 而这里是从老文件直接解析的（没过）。老版本留下的"该被剪掉的值"
     * （比如百度不认的 `ocr_lang = CHN`）会让两边天然不一致 —— 拿 sanitize
     * 之后的形态当基准，校验才既严格又不会误判。
     *
     * ⚠ 用 Value 比（键顺序无关）：Config 里的 HashMap 每次序列化顺序都不一样 */
    let want = serde_json::to_value(sanitize(cfg.clone())).unwrap_or_default();

    // ② 写进新目录（save_to 会把主文件、滚动备份、backup.key 全换成加密形态）
    if !ensure_writable(&new_dir) {
        crate::win::log("migrate: 新数据目录不可写 —— 放弃迁移");
        return None;
    }
    save_to(&config_path(), &cfg);
    // ③ 图标 / 模型整目录搬过去
    let _ = move_dir(&old_dir.join("icons"), &icons_dir());
    let _ = move_dir(&old_dir.join("models"), &new_dir.join("models"));
    // ④ 老备份逐个重新封装进备份目录（明文备份不能原样搬）
    let bdir = default_backup_dir();
    let mut moved = 0usize;
    let mut kept = 0usize;
    if let Ok(rd) = std::fs::read_dir(&old_dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            let Some(name) = p.file_name().and_then(|s| s.to_str()).map(|s| s.to_string()) else {
                continue;
            };
            if !p.is_file() || !is_config_family(&name) || name == "config.json" {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&p) else {
                kept += 1;
                continue;
            };
            // 已经是密文的原样搬；明文的先封再搬（用老密码，保证搬过去还能解）
            let body = if crate::crypto::looks_encrypted(&raw) {
                raw
            } else {
                match crate::crypto::seal(&raw, &old_pw) {
                    Ok(t) => t,
                    Err(_) => {
                        kept += 1;
                        continue;
                    }
                }
            };
            let dst = bdir.join(&name);
            if std::fs::write(&dst, body.as_bytes()).is_ok() {
                moved += 1;
            } else {
                kept += 1;
            }
        }
    }
    // log.on（空标记文件，不含数据）也搬；log.txt 刻意不搬
    let _ = std::fs::copy(old_dir.join("log.on"), new_dir.join("log.on"));

    // ⑤ 回读校验：新目录里那份必须和搬之前**完全一致**（按 JSON 值比，与键序无关）
    let back = load_from(&config_path());
    let got = serde_json::to_value(&back).unwrap_or_default();
    if got != want {
        /* 不一致就**保留老目录**，一份东西都不删。
         * 诊断只打"哪个字段不一样 + 两边长度" —— 不打值（那是用户数据）。 */
        let a: serde_json::Value = want.clone();
        let b: serde_json::Value = got.clone();
        let mut diff: Vec<String> = Vec::new();
        if let (Some(oa), Some(ob)) = (a.as_object(), b.as_object()) {
            for (k, va) in oa {
                match ob.get(k) {
                    Some(vb) if vb == va => {}
                    Some(vb) => diff.push(format!(
                        "{k}({}→{}字)",
                        serde_json::to_string(va).map(|s| s.len()).unwrap_or(0),
                        serde_json::to_string(vb).map(|s| s.len()).unwrap_or(0)
                    )),
                    None => diff.push(format!("{k}(没了)")),
                }
            }
            for k in ob.keys() {
                if !oa.contains_key(k) {
                    diff.push(format!("{k}(多了)"));
                }
            }
        }
        crate::win::log(&format!(
            "migrate: 回读校验不一致 —— 保留老目录，不删任何东西。差异字段：{}",
            diff.join("、")
        ));
        return Some(format!(
            "数据迁移校验没通过（差异字段：{}），旧目录已保留",
            diff.join("、")
        ));
    }

    // ⑥ 删老目录（含明文 config.json / 明文备份 / 旧日志）
    let removed = std::fs::remove_dir_all(&old_dir).is_ok();
    crate::win::log(&format!(
        "migrate: 完成 —— 备份搬了 {moved} 份、跳过 {kept} 份；旧目录{}",
        if removed { "已删除" } else { "删除失败（可手工删）" }
    ));
    Some(format!(
        "数据已迁到 exe 旁边的「{}」，备份在「{}」（搬了 {moved} 份备份）",
        DATA_DIR_NAME, BACKUP_DIR_NAME
    ))
}

/* ══════════════════════════════════════════════════════════════════════
 * r92：备份密码的**独立存档**（让"配置坏了还能解开备份"成为可能）
 *
 * ## 为什么必须独立存
 *
 * 加密备份的价值全在"主文件坏了还能救回来"。但密码原本**只存在
 * config.json 里** —— 主文件一坏、密码字段跟着没了，那份加密备份就
 * 永远解不开了。这是自相矛盾的：**保护数据的机制，反而让数据不可恢复**。
 *
 * 用户的真实遭遇就是这条：config.json 截断 → 密码读不出 →
 * 100 多份加密备份全部作废 → 落回默认配置。
 *
 * ## 做法
 *
 * 把密码另存一份到 `backup.key`（和 config.json 同目录、同样受
 * `%APPDATA%` 的文件系统权限保护）。它不是明文散落在各处 ——
 * 只是把"同一个秘密"多存一份，位置和 config.json 一样私密。
 *
 * ⚠ 安全性权衡（说清楚，别让人误以为这是加固）：
 *   这**不降低**也比不上"不存密码"的安全性 —— 能读 `%APPDATA%` 的程序
 *   本来就能读 config.json 里的密码。它换来的是**可恢复性**，
 *   代价是零（多一个小文件）。真正的威胁模型（同机恶意程序）两者一样。
 * ══════════════════════════════════════════════════════════════════════ */

/// 备份密码的独立存档路径。
pub fn backup_key_path() -> PathBuf {
    data_dir().join("backup.key")
}

/// 自定义备份目录的独立提示文件（DPAPI 封装）。
///
/// config.json 从 v1.4.0 起整份加密，主文件坏掉时
/// `configured_backup_dir()` 从密文里抠不出 `backup_dir`，于是自动恢复
/// 只会扫默认目录 —— 用户明明设过 D 盘备份目录，却一份都找不到。
/// 这个 sidecar 只存一个目录路径（同样用 DPAPI 封装，不落明文），
/// 让"主文件解不开"时仍能找回备份。
pub fn backup_dir_hint_path() -> PathBuf {
    data_dir().join("backup-dir.txt")
}

fn write_backup_dir_hint(dir: &str) {
    let p = backup_dir_hint_path();
    let dir = dir.trim();
    if dir.is_empty() {
        let _ = std::fs::remove_file(&p);
        return;
    }
    /* 和 backup.key 一样用 DPAPI 封一层：路径也会暴露用户名/目录结构，
     * 不该以明文躺在数据目录里。DPAPI 跟着当前 Windows 用户走 ——
     * "主配置损坏、同一用户启动"这个目标场景仍然能解开。 */
    let body = match crate::crypto::encrypt_dpapi(dir) {
        Ok(s) => s,
        Err(e) => {
            crate::win::log(&format!(
                "config: 备份目录提示加密失败（{e}）—— 不写明文，本次跳过"
            ));
            return;
        }
    };
    if let Err(e) = write_atomic(&p, body.as_bytes()) {
        crate::win::log(&format!("config: 备份目录提示写入失败（{e}）—— 不影响主流程"));
    }
}

fn read_backup_dir_hint() -> Option<String> {
    let s = std::fs::read_to_string(backup_dir_hint_path()).ok()?;
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let plain = if crate::crypto::looks_dpapi(s) {
        match crate::crypto::decrypt_dpapi(s) {
            Ok(v) => v,
            Err(e) => {
                crate::win::log(&format!(
                    "config: backup-dir 提示解不开（{e}）—— 换过 Windows 用户/机器？"
                ));
                return None;
            }
        }
    } else {
        /* 兼容开发期 / 早期测试留下的明文 sidecar。 */
        s.to_string()
    };
    let plain = plain.trim().to_string();
    if plain.is_empty() {
        None
    } else {
        Some(plain)
    }
}

/// 把备份密码写进独立存档（空密码 = 删掉存档）。
///
/// ⚠ v1.4.0：**存档本身也必须加密**。用户要求「所有本地数据都要加密，不能
///   以任何明文方式显示用户数据」—— 密码是最敏感的那一项，明文躺在
///   `backup.key` 里等于前功尽弃。
///
/// 用什么加密：DPAPI（跟着当前 Windows 用户走、不需要密码）。这里是唯一
/// 必须"无钥匙自解"的地方 —— 它是钥匙的钥匙，不能自己问自己要密码。
pub fn stash_backup_password(pw: &str) {
    let p = backup_key_path();
    let pw = pw.trim();
    if pw.is_empty() {
        let _ = std::fs::remove_file(&p);
        return;
    }
    let Ok(body) = crate::crypto::encrypt_dpapi(pw) else {
        crate::win::log("config: 备份密码存档加密失败（DPAPI 不可用）—— 不写明文");
        return;
    };
    /* 必须原子写：这个文件是"主文件解不开"时唯一的钥匙。裸 fs::write
     * 在磁盘满/杀软锁文件时可能留下空文件或半截内容，而主文件仍然用
     * 这个密码加密 —— 下次启动就永远解不开了。 */
    if let Err(e) = write_atomic(&p, body.as_bytes()) {
        crate::win::log(&format!(
            "config: 备份密码独立存档写入失败（{e}）—— 保留上一份，避免钥匙与密文错位"
        ));
    }
}

/// 从独立存档里读备份密码（读不到返回空串）。
///
/// 兼容三种形态：
///   · v1.4.0 起的 DPAPI 信封（正常路径）；
///   · 老版本的明文存档（`# 注释` + 一行密码）—— 读出来之后调用方会立刻
///     用 `stash_backup_password` 重写成加密的（见 `migrate_legacy_if_needed`）；
///   · 文件不存在 / 解不开 → 空串（调用方按"没有密码"处理）。
pub fn load_backup_password() -> String {
    let Ok(s) = std::fs::read_to_string(backup_key_path()) else {
        return String::new();
    };
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    if crate::crypto::looks_dpapi(s) {
        return match crate::crypto::decrypt_dpapi(s) {
            Ok(pw) => pw.trim().to_string(),
            Err(e) => {
                crate::win::log(&format!(
                    "config: backup.key 解不开（{e}）—— 换过 Windows 用户/机器？"
                ));
                String::new()
            }
        };
    }
    // 老格式：跳过以 # 开头的注释行，取第一行非空内容
    for line in s.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        return t.to_string();
    }
    String::new()
}

/// 备份文件名里的「详细时间」：本地时间 `YYYY-MM-DD HH-MM-SS`。
///
/// 用户要求备份文件名形如「文件名(详细时间).QuickAchieve」—— 时间必须是本地
/// 时间（备份是给人看的，UTC 时间用户对不上自己几点做的备份）。Windows 文件名
/// 不能含 `:`，时分秒之间用连字符。走 WinRT Calendar（已在依赖里）取本地时间；
/// 取不到就退回 UNIX 秒，绝不让备份因为拿不到时间而失败。
pub fn backup_stamp() -> String {
    #[cfg(windows)]
    {
        use windows::Globalization::Calendar;
        if let Ok(cal) = Calendar::new() {
            let _ = cal.SetToNow();
            let (y, mo, d) = (cal.Year(), cal.Month(), cal.Day());
            let (h, mi, s) = (cal.Hour(), cal.Minute(), cal.Second());
            if let (Ok(y), Ok(mo), Ok(d), Ok(h), Ok(mi), Ok(s)) = (y, mo, d, h, mi, s) {
                return format!(
                    "{:04}-{:02}-{:02} {:02}-{:02}-{:02}",
                    y, mo, d, h, mi, s
                );
            }
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| t.as_secs())
        .unwrap_or(0);
    format!("unix-{secs}")
}

/// 「立即备份」的文件名 —— 本地落盘与云端上传**完全同名**。
///
/// 用户原话：「本地备份的文件名是 config(2026-10-12 23-06-22).QuickAchieve，
/// 而备份到云端的文件名是 quickachieve-backup.json，这完全对不上……备份到云端的
/// 文件名完全没有必要自定义，直接把本地的拉上去就可以了呀」。
///
/// 所以现在**只有这一个命名口径**：本地写什么名字，云端就 PUT 什么名字，
/// 内容也是同一份字节（见 `backup_once`）。以前那套「基名 + 时间戳 + .json」
/// 的云端自定义名连同设置项一起删掉了。
pub fn backup_name(stamp: &str) -> String {
    format!("config({stamp}).QuickAchieve")
}

/// 滚动备份（每次改设置自动留的那份，只保留 1 份）。
///
/// ⚠ 必须跟 `backup_name` **区分开**：`save_to` 每次保存都会把同目录里旧的
/// 滚动备份删掉，如果两者同名，用户手动做的备份会被下一次改设置顺手删光。
/// 多一层 `.auto` 前缀，两族文件互不干扰。
pub fn rolling_backup_name(stamp: &str) -> String {
    format!("config.auto({stamp}).QuickAchieve")
}

/// 默认备份目录。
///
/// v2.23.118 起跟着存储模式走：
///   · 便携模式 → exe 旁边的 `Quick Achieve back`（拷走文件夹就换机）；
///   · 单 EXE / 自定义数据目录 → `<数据目录>\back`
///     （默认就是 `%APPDATA%\QuickAchieve\back`，exe 旁边不留东西）。
///
/// 建不出来（只读位置 / 盘满）就退回数据目录 —— 备份绝不能因为"目录不可写"
/// 而整个失败。
pub fn default_backup_dir() -> PathBuf {
    #[cfg(test)]
    {
        // 测试里绝不往 exe 旁边写（理由见 `test_scratch_dir`）
        data_dir()
    }
    #[cfg(not(test))]
    {
        static C: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        C.get_or_init(|| {
            if portable_mode() {
                let p = portable_backup_dir();
                if ensure_writable(&p) {
                    return p;
                }
                crate::win::log(&format!(
                    "config: 备份目录 {} 不可写，退回数据目录",
                    p.display()
                ));
                return data_dir();
            }
            let p = data_dir().join("back");
            if ensure_writable(&p) {
                p
            } else {
                crate::win::log(&format!(
                    "config: 备份目录 {} 不可写，退回数据目录",
                    p.display()
                ));
                data_dir()
            }
        })
        .clone()
    }
}

/// 两个路径是不是同一个（大小写 / 斜杠 / 尾部分隔符不敏感）。
fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    fn norm(p: &std::path::Path) -> String {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }
    norm(a) == norm(b)
}

/// 本地备份目录：用户在设置里指定的；没指定（或指定的不可用）就用默认备份目录。
/// 滚动备份、立即备份、WebDAV 同步前的时间戳快照、导出文件都落在这里。
pub fn backup_dir_of(cfg: &Config) -> PathBuf {
    let d = cfg.backup_dir.trim();
    if d.is_empty() {
        return default_backup_dir();
    }
    let p = PathBuf::from(d);
    /* v2.23.118：配置里可能还留着"便携时代的 exe 旁边备份目录"。
     * 单 EXE 模式下再往那儿写，等于又把 `Quick Achieve back` 建回 exe 旁边 ——
     * 直接忽略它，用默认备份目录（`%APPDATA%\QuickAchieve\back`）。 */
    if !portable_mode() && same_path(&p, &portable_backup_dir()) {
        return default_backup_dir();
    }
    // 目录不存在就试着建；建不出来（盘没了/权限）就退回默认目录，
    // 备份这件事绝不能因为"用户填了个怪路径"而整个失败。
    if std::fs::create_dir_all(&p).is_ok() && p.is_dir() {
        p
    } else {
        crate::win::log(&format!(
            "config: 备份目录 {:?} 不可用，回退到默认备份目录",
            p
        ));
        default_backup_dir()
    }
}

pub fn ensure_dirs() {
    let _ = std::fs::create_dir_all(icons_dir());
}

/// 读配置。
///
/// ⚠ 这里以前是 `unwrap_or_default()` —— **JSON 只要有一点解析不了，就整个
/// 静默换成默认配置**。用户重启电脑后看到「设置全没了、横条回到出厂」，
/// 最常见的原因就是它：写文件的过程中断电/被杀/杀软锁文件，留下半截 JSON，
/// 下次启动就静默归零，而且**连一句提示都没有**，用户根本不知道发生了什么。
///
/// 现在的行为：
///   * 主文件坏了 → 试着读 `config.json.bak`（上一份好配置）；
///   * 备份也没有 → 才用默认值，但会把坏文件另存为 `config.json.bad-<n>`，
///     同时写日志。用户至少还能手工捞回一部分内容，而不是"什么都没了"。
pub fn load() -> Config {
    let p = config_path();
    let mut c = load_from(&p);
    /* v2.23.64：**老配置也要把「已使用」提示关掉**（用户口径「提示好烦人」）。
     * 只改 serde 默认值只能影响"新装用户"，已经存过 `notify_feature: true` 的
     * 配置读进来还是 true。这里做一次性迁移：关掉、打标记、写回。 */
    /* v2.23.66：老配置的 `theme` 默认是 "system"（跟随 Windows 日/夜间）。
     * 现在默认改成「跟随页面」，把**没显式选过**的那些（还是 "system"）
     * 一次性迁到 "page"；用户自己选过 light/dark 的不动。 */
    /* v2.23.71：把「收藏这段文字」并进 bar_list（一次性）。它以前是横条上的固定
     * 按钮（fav_quick_show 控制），不进 bar_list —— 于是设置页里它和 @ocr/@img
     * 这些成员不是一套逻辑，「移出横条」也不生效。现在统一成成员：老配置里默认
     * 还在（fav_quick_show=true）的补到最前面；用户之前关掉的就不补。 */
    if !c.fav_quick_migrated {
        c.fav_quick_migrated = true;
        if c.fav_quick_show && !c.bar_list.iter().any(|x| x == BAR_FAVQUICK) {
            c.bar_list.push(BAR_FAVQUICK.to_string());
            crate::win::log("config: 迁移 —— 把 @favquick（收藏这段文字）并入横条成员列表");
        }
        save_to(&p, &c);
    }
    if !c.theme_migrated {
        c.theme_migrated = true;
        if c.theme == "system" {
            c.theme = "page".to_string();
            crate::win::log("config: 迁移 —— 主题 system → page（跟随页面明暗，一次性）");
        }
        save_to(&p, &c);
    }
    if !c.notify_quiet_migrated {
        c.notify_quiet_migrated = true;
        if c.notify_feature {
            c.notify_feature = false;
            crate::win::log("config: 迁移 —— 关闭「已使用」提示（v2.23.64 默认不再弹）");
        }
        save_to(&p, &c);
    }
    // 走到这里说明主文件**坏了**。必须把恢复出来的配置立刻写回去，
    // 否则磁盘上那份坏文件会一直躺着 —— 用户看到的仍然是「配置没回来」，
    // 而且下一次启动还要再走一遍同样的兜底。
    //
    // 什么时候才算坏：磁盘上的正式文件此刻**用不了**（读不出 / 解不开 / 不是配置）。
    // ⚠ v1.4.0：主文件是密文，"解析不出来"不再等于"坏了" —— 必须真的能解出
    //   一份配置才算可用，见 `main_file_usable`。
    if !main_file_usable(&p) && !is_locked() {
        crate::win::log("config: 磁盘上的配置不可用，已按恢复结果重建 config.json");
        save_to(&p, &c);
    }
    c
}

/// 主文件此刻是不是"能用"：存在 + 能解 + 能解析成配置。
///
/// 注意 `is_locked()` 单独判断：解不开的时候 `main_file_usable` 也是 false，
/// 但那种情况**绝不能**重建（会把完好的密文覆盖成默认配置）。
fn main_file_usable(path: &std::path::Path) -> bool {
    let Ok(s) = std::fs::read_to_string(path) else {
        return false;
    };
    match crate::crypto::unseal(&s, &load_backup_password()) {
        Ok(plain) => serde_json::from_str::<Config>(&plain).is_ok(),
        Err(_) => false,
    }
}

/// `load` 的可注入版本（测试专用）。
///
/// 生产路径永远用 `load()`。之所以把「读哪个文件」抽成参数，是为了能在
/// 单元测试里模拟真实事故场景 —— 把一份坏掉的 config.json 摆好，验证重启后
/// 用户配置**真的还在**，而不是静默变成默认值。这个性质没法靠读代码确认。
pub fn load_from(path: &std::path::Path) -> Config {
    ensure_dirs();
    let pw = load_backup_password();
    let parsed = match std::fs::read_to_string(path) {
        Ok(s) => {
            /* ⚠⚠ v1.4.0：**先判信封，再解析**。
             *
             * 顺序反了就是 r92 那个事故的翻版：`Config` 整份带
             * `#[serde(default)]`，密文信封也会"解析成功"但内容全默认。
             * 明文（老版本 / 迁移前的文件）原样放行。 */
            let plain = match crate::crypto::envelope_version(&s) {
                Some(v) => match crate::crypto::unseal(&s, &pw) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        /* 解不开有两种：钥匙没了（换机/换用户）或者文件坏了。
                         * 两种都**绝不能覆盖**原文件 —— 见 LOCKED 的注释。 */
                        crate::win::log(&format!(
                            "config: config.json 是加密的（信封 v{v}）但解不开：{e}"
                        ));
                        LOCKED.store(true, Ordering::SeqCst);
                        None
                    }
                },
                None => Some(s.clone()),
            };
            match plain {
                Some(p) => match serde_json::from_str::<Config>(&p) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        crate::win::log(&format!("config: config.json 解析失败（{e}），尝试读备份"));
                        preserve_broken(path, &s);
                        match load_backup_of(path) {
                            Some(c) => {
                                // v2.23.17：从备份救回来了 → 标记，稍后强制写回主文件
                                RECOVERED.store(true, Ordering::SeqCst);
                                Some(c)
                            }
                            None => {
                                crate::win::log("config: 备份也没有，用默认配置启动（坏文件已留档）");
                                None
                            }
                        }
                    }
                },
                // 解不开：留档可以（密文留档仍是密文），但绝不当作"配置已恢复"
                None => {
                    preserve_broken(path, &s);
                    match load_backup_of(path) {
                        Some(c) => {
                            crate::win::log("config: 主文件解不开，但备份能用 —— 本次按备份启动");
                            /* ⚠ v2.23.17：**从备份救回来就把锁解开**。
                             *
                             * 原来的写法只置 LOCKED、从不清除 —— "主文件解不开"
                             * 这一下会把整个进程的保存全部锁死：明明已经从滚动备份
                             * 里救回了一份好配置，却既不写回、之后所有保存也都是
                             * 空操作（只写日志）。用户看到的是"设置改了立刻生效、
                             * 重启全没了"，每次启动都复现，只能手工删 config.json。
                             *
                             * 备份可用 = 数据没丢 → 解除锁；下面的写回逻辑会把这份
                             * 好配置落到主文件（坏文件已由 `preserve_broken` 留档）。 */
                            LOCKED.store(false, Ordering::SeqCst);
                            RECOVERED.store(true, Ordering::SeqCst);
                            Some(c)
                        }
                        None => None,
                    }
                }
            }
        }
        // 文件压根不存在 = 第一次运行，不是错误
        Err(_) => None,
    };
    // 读到几处值都要做一次归一，不只是从备份恢复的那条。
    //
    // 旧版本设置页给过一个「纯中文 = CHN」，而百度**没有**这个枚举值。
    // 只在 `apply_view`（恢复云端备份那条路）里归一是不够的：本地 config.json
    // 同样可能存着 CHN，于是设置页两个语言按钮一个都不亮 —— 用户看着像设置丢了，
    // 而识别请求又一直返回参数错误。两头都对不上。
    //
    // r91：sanitize 之后**有修改就写回磁盘**。
    //
    // 为什么以前不写也"没出事"：剪掉的东西只影响内存视图，下次启动还会再剪
    // 一遍 —— 功能上无感。但有两个真实的代价：
    //   1. 用户手动看 config.json 时，幽灵条目还躺在里面（他刚在界面上
    //      确认过"已经没有了"，文件里却在 —— 像没修干净）；
    //   2. 每次启动都要重跑一遍剪除（枚举内置引擎 + 建HashSet，纯浪费）。
    //
    // 判据用「序列化结果是否一致」：sanitize 改的字段不止 bar_list 一个
    // （语言归一 / OCR 名单 / WebDAV 地址…），逐个 diff 太碎；整个 JSON
    // 对比一次最省心，且只在启动时跑一次（几 KB 的序列化，微秒级）。
    /* ⚠ 判据必须用 `serde_json::Value` 比，**不能**比 `to_string` 的结果：
     * `Config` 里有好几个 `HashMap`（overrides / fav_panel_sizes / ocr_keys…），
     * 每次序列化的键顺序是随机的 —— 同一份配置两次 to_string 出来的文本
     * 就可能不一样。v1.4.0 第一版迁移校验就是被这个坑到："差异字段"一个都没有，
     * 但字符串不相等，于是迁移永远判失败。 */
    let before = parsed
        .as_ref()
        .map(|c| serde_json::to_value(c).unwrap_or_default());
    let raw = parsed.map(sanitize).unwrap_or_else(|| {
        /* v2.23.80：**全新安装也要过一遍 sanitize**。
         *
         * 以前这里是无文件时直接 `Config::default()`。代价很具体：
         * `grid_pages` 的播种（`grid_seeded` → 把横条成员抄成第一页）写在
         * `sanitize` 里，跳过它就意味着新装用户的网格页**一页都没有** ——
         * 第一次按 Ctrl+Shift+G 打开网格、点空格子加内容时，
         * `set_grid_items` 找不到可写的页，命令静默成功但什么都没存
         * （用户看到的是「点了添加，格子还是空的」），要等第二次启动
         * 才被播种修好。
         *
         * 只对「真的没有配置文件」走这条；文件存在但解不开（`LOCKED`）时
         * `parsed` 也是 None，但那种情况写回会被 `main_file_usable` 拦住，
         * 这里播种的只是内存里的默认配置，不会覆盖用户的密文。 */
        sanitize(Config::default())
    });
    /* 老用户的配置里可能早就设了自定义备份目录，但 sidecar 是这一版才加的。
     * 正常启动（配置可读）时补写一次；主文件解不开时**绝不能**写 —— 那时
     * raw 是默认配置，会把仅存的 backup-dir 提示抹掉。 */
    if path == config_path()
        && before.is_some()
        && !is_locked()
        && !crate::PROBE.load(std::sync::atomic::Ordering::SeqCst)
    {
        write_backup_dir_hint(&raw.backup_dir);
    }
    if let (Some(before), true) = (&before, path.exists()) {
        let after = serde_json::to_value(&raw).unwrap_or_default();
        /* v2.23.17：从备份救回来的情况，即使归一没有改动也要写回 ——
         * 否则那份坏掉的 config.json 原地不动，下次启动再救一遍，
         * 用户看到的是"每次启动都丢设置"。 */
        if before != &after || RECOVERED.swap(false, Ordering::SeqCst) {
            /* ⚠ r99：这里必须写回**刚读的那个 path**，不能写 `save()`。
             *
             * `save()` 写的是全局 `config_path()`（真实 `%APPDATA%`）。而
             * `load_from` 是可注入版本 —— 测试传的是临时文件。原来这一行是
             * `save(&raw)`，于是**任何测试只要触发一次"启动归一有修改"，
             * 就会把测试用的那份配置写进用户真实的数据目录**。
             *
             * 真实事故（2026-10-22）：`cargo test` 跑完，用户的
             * `config.json` 变成了一份 `delay_ms = 4321` 的测试配置 ——
             * 自定义引擎、收藏夹、图标、OCR/WebDAV 密钥全没了，而且因为
             * `backup_password` 跟着变成空串，启动时 `stash_backup_password("")`
             * 还把 `backup.key`（解开加密备份的唯一钥匙）删掉了。
             * 写回自己的 path，这条污染链就断了。 */
            save_to(path, &raw);
            crate::win::log("config: 启动归一有修改，已写回磁盘");
        }
    }
    raw
}

// （下面的 sanitize 系列：把配置里那些「历史上写进去过、现在不该再出现的值」归一。）
/* ==================================================================== */
/* 收藏夹                                                                */
/* ==================================================================== */

/// 收藏夹里的一条内容（文字或图片，都带备注）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FavItem {
    pub id: String,
    /// `"text"` 或 `"image"`
    #[serde(default = "default_fav_kind")]
    pub kind: String,
    /// kind = text 时的内容
    #[serde(default)]
    pub text: String,
    /// kind = text 时带格式的内容（**已白名单 sanitize 的 HTML 子集**：
    /// 只允许 span/div/p/b/i/u/… 与 color / font-weight / font-style /
    /// text-decoration 等几个 style 属性）。空 = 纯文本（老数据、或用户
    /// 没粘过带格式的内容）。显示与复制都以它为准，text 是它的纯文本影子，
    /// 供预览/搜索等不需要格式的场合用。
    ///
    /// 为什么要存 HTML：用户从网页 / Word 复制的文字是带颜色的（红字标题、
    /// 高亮批注…），早先只存纯文本，颜色全丢 —— 报过「收藏夹文本框的文字
    /// 颜色要跟着文本的格式走」。 sanitize 在前端粘贴时做（shared.js
    /// qsSanitizeRichText），后端不信任任何来源的这段 HTML。
    #[serde(default)]
    pub html: String,
    /// kind = image 时的 dataURL（导入时已压过，控制配置体积）
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub remark: String,
}

fn default_fav_kind() -> String {
    "text".to_string()
}

/// 老配置里没有 `bar_dim_alpha` 这个键时的默认待机透明度。45% 已经能明显
/// 「让开」背后的内容，又不至于看不清横条上的图标。
fn default_dim_alpha() -> u32 {
    45
}

/// 渐隐延迟默认 1.5 秒：够看清横条内容，又不至于长时间亮着挡视线。
/// 0 = 立即变淡（旧行为）；上限 10 秒，见 sanitize。
fn default_dim_delay_ms() -> u32 {
    1500
}

/// 新增的布尔开关默认值（老配置里没有这个键时取 `true`）。
/// 目前只有 `ocr_stay_default` / `img_enable` / `img_add_to_bar` / `bar_need_text` 用它。
fn default_true() -> bool {
    true
}

/// 右下角提示的默认显示秒数（3 秒）：够看清"正在使用：划词搜索 · 记事本"，
/// 又不至于在屏幕上赖着。配置缺失/被手改成 0 时都走这里。
fn default_notify_seconds() -> u32 {
    3
}

/// 横条无操作自动收起的默认秒数（5 秒 —— 用户指定的那个数）。
fn default_bar_idle_sec() -> u32 {
    5
}

/// 鼠标离开多远自动收起的默认像素（400 —— 大约是 1080p 屏宽的 1/5，够区分
/// "顺手挪一下"和"人已经去干别的了"）。
fn default_bar_away_px() -> i32 {
    400
}

/// 横条首选弹出方向的默认值：文字**上方**。
///
/// 沿袭 v1.5.3 及以前的行为（`layout_bar` 里"上方优先、放不下翻下方"），
/// 老配置里没有这个键、或手改成乱七八糟的值时，都回到这一个。
fn default_bar_pos() -> String {
    "above".to_string()
}

/// 横条触发方式的两个合法值（v2.14.0）。互斥 —— 同一时刻只可能是一个。
pub const BAR_TRIGGER_ALWAYS: &str = "always";
pub const BAR_TRIGGER_CTRL: &str = "ctrl";

/// 老配置里没有这个键、或值被手改成乱七八糟时，都回到「老行为」。
///
/// 默认必须是 `always`：升级上来的用户**没有**按 Ctrl 划字的习惯，
/// 默认给 `ctrl` 等于"升级完横条就不弹了"，那是灾难级体验。
fn default_bar_trigger_mode() -> String {
    BAR_TRIGGER_ALWAYS.to_string()
}

/// 触发方式的白名单归一：只认 `always` / `ctrl`，其余（含空串、大小写混写、
/// 手塞的 `true`/`1`）一律回 `always`。
///
/// 一条入口两处用：`sanitize`（读配置 / 恢复备份）与 main.rs 的
/// `apply_one_setting`（设置页点选）—— 两边同一口径，才不会"点了却没生效"。
pub fn normalize_bar_trigger_mode(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        BAR_TRIGGER_CTRL => BAR_TRIGGER_CTRL.to_string(),
        _ => default_bar_trigger_mode(),
    }
}

/// 弹出方向的白名单归一：只认 `above` / `below`，别的（含空串）一律回默认。
///
/// 一条入口给两处用：`sanitize`（读配置/恢复备份时）和 main.rs 的
/// `apply_one_setting`（设置页点选时）—— 两边口径一致，才不会出现
/// "界面选了下、存进去的却是别的"。
pub fn normalize_bar_pos(s: &str) -> String {
    match s {
        "below" => "below".to_string(),
        _ => default_bar_pos(),
    }
}

/// 识图多选名单的默认值：两家**框选完直接出结果**的真上传引擎
/// （r70 起 = Yandex + SauceNAO，实测通过；百度当前上传被反爬拒绝，退出默认）。
///
/// 历史：r55「必应 + ascii2d」→ r57「必应 + Lens」（POST 路死了之后的次优解）
/// → r61「百度 + Yandex」（改成真上传）→ r70「Yandex + SauceNAO」
/// （百度复测固定 Reject）。每一轮都跟着实测走，理由见 imgsearch.rs 模块注释。
///
/// ⚠ 为什么不能只写 `#[serde(default)]`：那样 serde 会用 `Vec::default()`
///   （**空数组**）而不是这里的名单。空名单对老配置有两处别扭：
///   ① 设置页「要搜哪些引擎」一格勾选都不亮，用户以为功能是坏的；
///   ② 虽然 `img_plan` 有"名单空就退回 DEFAULT_ENGINES"的兜底（识图照旧能
///      用），但界面和实际行为不一致，比直接给默认值更难懂。
///   所以这里显式给默认值 —— 老配置升级上来也是这两家，与新装机一致。
fn default_img_engines() -> Vec<String> {
    imgsearch::DEFAULT_ENGINES.iter().map(|s| s.to_string()).collect()
}

/// `app_launch_delay` 的默认值：900ms。
///
/// 这个数字不是拍脑袋 —— 见 `CustomEngine::app_launch_delay` 的注释：r60 就是
/// 为了修「应用确实开了，但快捷键没触发」而加的一拍等待，那一拍原本写死在
/// main.rs 里（`let settle = Duration::from_millis(900)`），r76 把它提成可配置。
pub fn default_app_launch_delay() -> u32 {
    900
}

/// AI 识图：打开网址后等多久发第一发 Ctrl+V（默认 1200ms）。
fn default_ai_paste_delay() -> u32 {
    1200
}

/// AI 识图：Ctrl+V 之后等多久发 Enter（默认 900ms）。
///
/// 900ms 是让图先上传/转成缩略图、发送按钮从禁用变可点 —— 太早回车等于发了
/// 个空消息（有的站直接忽略，看起来像没反应）。
fn default_ai_enter_delay() -> u32 {
    900
}

/// 收藏夹的一个分组。一级目录和二级目录**共用**这个结构：
/// 一级可以同时有 items（直接收藏的内容）和 children（二级目录）；
/// 二级只会有 items（children 被忽略 —— 用户要求最多两级）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FavGroup {
    pub id: String,
    pub name: String,
    /// 放进横条时的图标（dataURL）。空 = 用默认的 ★ 徽标
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub items: Vec<FavItem>,
    /// 二级目录
    #[serde(default)]
    pub children: Vec<FavGroup>,
}

/// 横条上收藏夹按钮的哨兵名：`@fav:<groupId>`。
pub const FAV_PREFIX: &str = "@fav:";

pub fn is_fav_sentinel(name: &str) -> bool {
    name.starts_with(FAV_PREFIX)
}

/// 收藏树里所有目录的 id（一级 + 二级）。
pub fn fav_group_ids(groups: &[FavGroup]) -> std::collections::HashSet<String> {
    fn walk(g: &FavGroup, out: &mut std::collections::HashSet<String>) {
        out.insert(g.id.clone());
        for c in &g.children {
            walk(c, out);
        }
    }
    let mut out = std::collections::HashSet::new();
    for g in groups {
        walk(g, &mut out);
    }
    out
}

/// 剪掉 `bar_list` 里指向**已经不存在的目录**的 `@fav:<id>` 哨兵。返回剪掉几个。
///
/// 用户报过：把某个目录放进横条，然后把那个目录删掉 —— 横条上那一格不但没收起，
/// 还显示成一串看不懂的 id。原因是删目录只改 `favorites`，`bar_list` 里那根哨兵
/// 谁也不管：`ui/bar.js` 渲染时会把它过滤掉（所以横条本体看着还正常），
/// 但**设置页「横条上的引擎」列表是直接照 bar_list 渲染的**，于是把哨兵原文
/// 当成引擎名显示出来（用户看到的就是"乱码"）。
///
/// 做成**单点清理**：任何改到收藏树的路径（设置页删除、载入备份、从云端恢复、
/// 导入配置）最后都会经过 `set_setting("favorites")` 或 `sanitize()`，两边都调它，
/// 就不会再有第二条漏网的路径。
pub fn prune_dangling_fav_sentinels(cfg: &mut Config) -> usize {
    let ids = fav_group_ids(&cfg.favorites);
    let before = cfg.bar_list.len();
    cfg.bar_list.retain(|n| {
        if !is_fav_sentinel(n) {
            return true;
        }
        ids.contains(&n[FAV_PREFIX.len()..])
    });
    // 顺手把「按目录记住的面板尺寸」里指向已删目录的键也清掉 —— 目录没了，
    // 那份尺寸永远不会再被读到，留着只是配置里的垃圾（也是"这个收藏夹的
    // 残留信息"）。`_root` 那个键不属于任何目录，保留。
    cfg.fav_panel_sizes.retain(|k, _| {
        if !is_fav_sentinel(k) {
            return true;
        }
        ids.contains(&k[FAV_PREFIX.len()..])
    });
    before - cfg.bar_list.len()
}

/// 在收藏树里按 id 找一条内容（一级和二级都会翻）。
pub fn find_fav_item<'a>(groups: &'a [FavGroup], id: &str) -> Option<&'a FavItem> {
    for g in groups {
        if let Some(it) = g.items.iter().find(|i| i.id == id) {
            return Some(it);
        }
        if let Some(it) = find_fav_item(&g.children, id) {
            return Some(it);
        }
    }
    None
}

pub(crate) fn sanitize(mut c: Config) -> Config {
    // 界面语言：只认 zh / en（见 normalize_ui_lang）。脏值落回中文而不是报错 ——
    // 语言只是一个显示偏好，不该让整个配置读不进来。
    let lang = normalize_ui_lang(&c.ui_lang);
    if c.ui_lang != lang {
        crate::win::log(&format!("config: 界面语言 {:?} 不认识，归一为 zh", c.ui_lang));
        c.ui_lang = lang;
    }
    let want = crate::ocr::normalize_lang(&c.ocr_lang);
    if c.ocr_lang != want {
        crate::win::log(&format!(
            "config: 识别语言 {:?} 不是百度的合法值，归一为 {:?}",
            c.ocr_lang, want
        ));
        c.ocr_lang = want.to_string();
    }
    // 识别引擎只认注册表里登记过的 id（baidu / windows / tencent / …），
    // 其它一概退回百度（最稳的默认）。
    // ⚠ 别再写死 `!= "baidu" && != "windows"`：需求 2 之后引擎有十几家，
    //   写死的白名单会把用户新配的引擎在下次读配置时"归一"掉 ——
    //   表现是"设了腾讯云，重启又变回百度"。
    if crate::ocr_engines::find(&c.ocr_engine).is_none() {
        crate::win::log(&format!(
            "config: 识别引擎 {:?} 不认识，归一为 baidu",
            c.ocr_engine
        ));
        c.ocr_engine = "baidu".to_string();
    }
    // OCR 文本整理的空格档位只认三个值，其它一律回到 smart（老版本的行为）。
    if !matches!(c.ocr_clean_space.as_str(), "off" | "smart" | "force") {
        crate::win::log(&format!(
            "config: 文本整理空格档位 {:?} 不认识，归一为 smart",
            c.ocr_clean_space
        ));
        c.ocr_clean_space = "smart".to_string();
    }
    /* ---- v1.5.16：翻译（多引擎，口径同 OCR 那两段） ----
     *
     * 目标语言只认 `trans::LANGS` 里的代码。脏值（手改配置、老版本留的空串）
     * 一律归一成简体中文 —— 界面上「翻译成中文」是默认，绝不能变成一个空下拉。 */
    let want_target = crate::trans::normalize_lang(&c.trans_target);
    if want_target != c.trans_target {
        crate::win::log(&format!(
            "config: 翻译目标语言 {:?} 不认识，归一为 {:?}",
            c.trans_target, want_target
        ));
        c.trans_target = want_target;
    }
    // 默认引擎只认注册表里登记过的 id（siliconflow / zhipu / dashscope / …），
    // 其它一概退回硅基流动（国内直连、有免费额度的默认）。
    if crate::trans_engines::find(&c.trans_engine).is_none() {
        crate::win::log(&format!(
            "config: 翻译引擎 {:?} 不认识，归一为 siliconflow",
            c.trans_engine
        ));
        c.trans_engine = "siliconflow".to_string();
    }
    // 同时翻译的名单：只认注册表里登记过的 id，并去掉默认引擎自己与重复项
    // （默认引擎**一定**参与，不该在"额外"名单里再出现一次 —— 与 ocr_multi 同口径）。
    {
        let def = c.trans_engine.clone();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let before = c.trans_multi.len();
        c.trans_multi.retain(|id| {
            crate::trans_engines::find(id).is_some() && *id != def && seen.insert(id.clone())
        });
        if c.trans_multi.len() != before {
            crate::win::log(&format!(
                "config: 同时翻译名单里有 {} 项不认识 / 重复 / 就是默认引擎，已清理",
                before - c.trans_multi.len()
            ));
        }
    }
    // ---- r47：旧开关 `ocr_parallel` → 新列表 `ocr_multi` 的一次性迁移 ----
    //
    // 老语义是「**本地 + 设置里配的那家**同时跑」，而且那个组合是写死的
    // （旧 `parallel_engines()` 返回 `["windows", online]`）。所以开关为 true 的
    // 用户迁成"额外同时跑本地"，升级前后的识别行为**逐字不变**；
    // 迁完把老开关落回 false —— 新代码不再读它，留着只会在文件里误导人。
    // 想关掉：在新界面里取消勾选「本地识别」即可。
    if c.ocr_parallel {
        if c.ocr_multi.is_empty() {
            c.ocr_multi.push("windows".to_string());
        }
        c.ocr_parallel = false;
        crate::win::log("config: 旧的「双引擎并行识别」开关已迁移为「同时识别：[windows]」");
    }
    // 同时识别的名单：只认注册表里登记过的 id，并去掉默认引擎自己与重复项
    // （默认引擎**一定**参与，不该在"额外"名单里再出现一次）。
    {
        let def = c.ocr_engine.clone();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let before = c.ocr_multi.len();
        c.ocr_multi.retain(|id| {
            crate::ocr_engines::find(id).is_some() && *id != def && seen.insert(id.clone())
        });
        if c.ocr_multi.len() != before {
            crate::win::log(&format!(
                "config: 同时识别名单里有 {} 项不认识 / 重复 / 就是默认引擎，已清理",
                before - c.ocr_multi.len()
            ));
        }
    }
    // WebDAV 地址只存「用户填的那一段」。
    // 老版本会把软件自己的子目录（QuickAchieve/）一起写进配置，用户打开设置页
    // 看到那一截会以为必须手填 —— 用户明确说过"补全 /QuickAchieve/ 就够了，再多不用"。
    // 读进来时还原成纯根地址；子目录在真正发请求时由 webdav::normalize_base 补，
    // 最终访问的地址一字不差。
    let want_url = crate::webdav::normalize_input(&c.webdav_url);
    if want_url != c.webdav_url {
        crate::win::log(
            "config: WebDAV 地址里带的软件子目录已还原成根地址（子目录发请求时会自动补）",
        );
        c.webdav_url = want_url;
    }
    // 横条上指向已删除目录的收藏夹哨兵：读配置时就清掉。
    // 这样即使用户的手工编辑 / 一份旧备份里带着这种残留，启动后也不会冒出来。
    let pruned = prune_dangling_fav_sentinels(&mut c);
    if pruned > 0 {
        crate::win::log(&format!(
            "config: 清掉 {pruned} 个指向已删除收藏目录的横条哨兵"
        ));
    }
    // 同理：外部软件被删掉后，横条上那根 @app:<id> 哨兵也该在读配置时就清掉。
    let pruned_apps = prune_dangling_app_sentinels(&mut c);
    if pruned_apps > 0 {
        crate::win::log(&format!(
            "config: 清掉 {pruned_apps} 个指向已删除外部软件的横条哨兵"
        ));
    }
    // 智能直达同理：入口被删掉后，横条上那根 @go:<id> 不该留成死格子。
    /* 网格页第一次可用：把横条成员抄过去当初始内容（只做一次）。
     * 用户之后清空/增删都不再触发 —— 见 `grid_seeded` 的注释。 */
    if !c.grid_seeded {
        c.grid_list = c.bar_list.iter().filter(|n| *n != SEP).take(60).cloned().collect();
        c.grid_seeded = true;
        crate::win::log("config: 网格内容首次从横条播种");
    }
    /* 网格页（多页）归一：老配置补「默认」页、id/名字补齐、清悬空的应用绑定、
     * 并让 `grid_list` 始终是默认页的镜像。放在播种之后 —— 新用户那一次播种
     * 的结果要成为第一页的内容。 */
    let grid_fixed = normalize_grid_pages(&mut c);
    if grid_fixed > 0 {
        crate::win::log(&format!(
            "config: 网格页归一完成（{} 处改动，现有 {} 页 / {} 条应用绑定）",
            grid_fixed,
            c.grid_pages.len(),
            c.grid_app_pages.len()
        ));
    }
    /* v2.12.6：老默认值 `ctrl+c` 抢了系统复制，读配置时就换掉。
     * 放在这里（而不是只在 UI 上显示新值）的理由和上面几条一样 ——
     * 本地配置 / 备份恢复 / 云端恢复 / 手改文件，每一路都该干净。 */
    migrate_legacy_grid_hotkey(&mut c);
    let pruned_go = prune_shortcut_sentinels(&mut c);
    if pruned_go > 0 {
        crate::win::log(&format!(
            "config: 清掉 {pruned_go} 个指向已删除直达入口的横条哨兵"
        ));
    }
    /* r89：横条里**找不到定义**的引擎名（用户报的那个 bug）。
     *
     * 症状是"横条上明明有、引擎库里搜不到"—— 因为引擎库的数据源是
     * 「内置目录 + custom_engines」，孤儿名字在哪都查不到，只在 bar_list 里躺着。
     * 放在这里（读配置的统一归一点）而不是只放 UI 侧，理由和上面两条一样：
     * 配置可能从本地 / 备份 / 云端恢复 / 导入进来，每一路都该干净。 */
    /* 自定义引擎里的「空壳」记录：有按键序列但种类丢了 → 认回快捷键类。
     * ⚠ 真·空壳**不删、不从横条摘**（用户明确要求"不能把它删掉"）——
     *   横条 / 设置页那边会把它显示成"待补全"，由用户自己补。 */
    let repaired = repair_dead_custom_engines(&mut c);
    if repaired > 0 {
        crate::win::log(&format!(
            "config: 救回 {repaired} 条自定义引擎（有按键序列但没有种类，已按快捷键类处理）"
        ));
    }
    let pruned_undefined = prune_undefined_bar_engines(&mut c);
    if pruned_undefined > 0 {
        crate::win::log(&format!(
            "config: 清掉 {pruned_undefined} 个横条里没有定义的引擎名（孤儿条目）"
        ));
    }
    /* 横条的「按应用专项」也要走同一道清洗 —— 它和 `bar_list` 是同一类内容，
     * 判定口径必须一致（`bar_member_defined`）。剪空的整条绑定会被丢掉，
     * 展示上就等于"这个应用回退默认横条"。放在 prune 之后，因为这里要用
     * 已经修好的 `custom_engines` 来判断引擎名是否还有定义。 */
    let bar_app_fixed = normalize_bar_app_items(&mut c);
    if bar_app_fixed > 0 {
        crate::win::log(&format!(
            "config: 横条按应用专项归一完成（{} 处改动，现有 {} 条绑定）",
            bar_app_fixed,
            c.bar_app_items.len()
        ));
    }
    // r56：「最近使用」名单里那些已经不存在的引擎（用户在设置里删了它），
    // 读配置时就剔掉。不清的话，面板那一栏会给一颗点了 404 的格子。
    let pruned_recent = normalize_recent(&mut c);
    if pruned_recent > 0 {
        crate::win::log(&format!(
            "config: 最近使用名单里 {pruned_recent} 个引擎已不存在，已清理"
        ));
    }
    /* 横条自动收起的两条阈值（2026-10-23）：手改配置文件 / 老备份恢复进来的
     * 值可能离谱（`bar_idle_sec: 99999` = 永远不收；`bar_away_px: 3` = 一动就没）。
     * 界面上是滑块，但配置文件是明文可编辑的，读的时候还得夹一道。
     *   · 0 一律保留 —— 那是"关掉这条"的合法值；
     *   · 秒数上限 300（5 分钟），像素上限 4000（够大屏）。 */
    if c.bar_dim_delay_ms > 10_000 {
        crate::win::log(&format!(
            "config: 渐隐延迟 {} ms 太离谱，夹到 10000 ms",
            c.bar_dim_delay_ms
        ));
        c.bar_dim_delay_ms = 10_000;
    }
    if c.bar_idle_sec > 300 {
        crate::win::log(&format!(
            "config: 无操作收起 {} 秒太离谱，夹到 300 秒",
            c.bar_idle_sec
        ));
        c.bar_idle_sec = 300;
    }
    if !(0..=4000).contains(&c.bar_away_px) {
        crate::win::log(&format!(
            "config: 鼠标远离阈值 {} px 不合法，夹到 400 px",
            c.bar_away_px
        ));
        c.bar_away_px = default_bar_away_px();
    }
    /* 弹出方向（2026-10-24）：白名单外的一律回「上方」。serde 默认已经是
     * above，这里挡的是手改配置 / 老备份恢复进来的脏值。 */
    if !matches!(c.bar_pos.as_str(), "above" | "below") {
        crate::win::log(&format!(
            "config: 弹出位置 「{}」 不合法，回到「上方」",
            c.bar_pos
        ));
        c.bar_pos = normalize_bar_pos(&c.bar_pos);
    }
    /* 触发方式（v2.14.0）：只认 always / ctrl。手改成别的（`true`、`ctrlDown`、
     * 空串…）一律回 always —— 回到"老行为"是唯一安全的兜底：用户宁可多弹，
     * 也不能因为一个脏值让横条**再也不弹**。 */
    if !matches!(c.bar_trigger_mode.as_str(), BAR_TRIGGER_ALWAYS | BAR_TRIGGER_CTRL) {
        crate::win::log(&format!(
            "config: 触发方式 「{}」 不合法，回到「选中即弹」",
            c.bar_trigger_mode
        ));
        c.bar_trigger_mode = normalize_bar_trigger_mode(&c.bar_trigger_mode);
    }
    /* GitHub 令牌（2026-10-24）：粘贴进来的值经常带三种垃圾 ——
     *   ① 首尾空白/换行（从网页上框选复制的典型形态）；
     *   ② 中间夹的换行（终端里 `echo` 出来的样子）；
     *   ③ 外层引号（`"ghp_xxx"` / `'ghp_xxx'`）。
     * 这些都会让 `Authorization: Token …` 直接 401，而用户完全看不出为什么。
     * 这里在读配置时就洗干净；空串是合法值（= 匿名请求）。 */
    let tok = c
        .github_token
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .chars()
        .filter(|ch| !ch.is_whitespace() && !ch.is_control())
        /* 长度上限：GitHub 的令牌最长也就 255 左右（fine-grained 更短）。
         * 512 足够容错，再长的一定是粘贴了别的东西 —— 截断而不是拒绝，
         * 免得用户填了个带说明文字的值就整个更新功能不工作。 */
        .take(512)
        .collect::<String>();
    if tok != c.github_token {
        crate::win::log(&format!(
            "config: GitHub 令牌格式归一（{} → {} 字符）",
            c.github_token.chars().count(),
            tok.chars().count()
        ));
        c.github_token = tok;
    }
    c
}

/// 「最近使用」名单归一：去重（保留**最后一次**出现的位置）、
/// 剔掉**当前配置里不存在**的引擎。返回剔掉了几项。
///
/// 判据用"配置里现在认不认这个引擎"，和 `imgsearch::normalize_list` 一个路子：
/// 网页引擎看 `bar_list` + 自定义引擎，快捷键和外部软件各有各的表。
/// 为什么不在 UI 侧做：配置可能被手工编辑、从旧备份恢复、跨机器同步 ——
/// 每一路进来的都得干净，只在读配置这一处归一最靠得住。
/// 「最近使用」最多摆几个：只认 5/10/15/20，别的退回 10。
/// 设置页就给这四档（用户原话：「可以选择最多呈现最近使用的 5 个、10 个、15 个
/// 或者 20 个」），所以这里是个**封闭集合**而不是范围夹取。
pub fn normalize_recent_max(n: usize) -> usize {
    match n {
        5 | 10 | 15 | 20 => n,
        _ => 10,
    }
}

/// 记一笔"最近用了这个引擎"。点了面板里那颗格子时调。
///
/// 语义是"最近一次排最前"，所以实现成**插到最前面**（不是 push 到尾部 ——
/// 那要在展示时整个 reverse，每处展示都得记得反一次，容易漏）。
/// 去重：同名的先把旧的划掉再插，于是同名只出现一次、且位置是最新的。
/// 上限：名单本身可以无限长（它不是配置里要展示的东西），但**没必要**攒
/// 几十年 —— 超过 200 条就把尾巴裁掉，配置文件不会因此无上限膨胀。
pub fn note_recent_engine(cfg: &mut Config, engine: &str) {
    let name = engine.trim();
    if name.is_empty() {
        return;
    }
    cfg.recent_engines.retain(|e| e != name);
    cfg.recent_engines.insert(0, name.to_string());
    // 名单长度上限。200 条足够覆盖"换着用几十家引擎"的场景，
    // 又不至于让 config.json 因为一个使用记录变得难读。
    const RECENT_KEEP: usize = 200;
    if cfg.recent_engines.len() > RECENT_KEEP {
        cfg.recent_engines.truncate(RECENT_KEEP);
    }
}

/// 把「最近使用」名单收干净：**去重**，同名的只留最近那一次。
///
/// ⚠ r57 修的一个真 bug：这里以前还按"配置里认不认识这个名字"过滤，判据是
///   `bar_list` + 自定义引擎 + 外部软件。结果**面板里点过、但没固定到横条上的
///   引擎全被当成"不认识"删掉了** —— 而"最近使用"这一栏存在的意义恰恰就是
///   "点那些没固定在横条上的引擎"。于是用户点了十几次，那一栏永远是空的。
///
///   现在**不再做存在性过滤**。理由：
///     · 前端 `renderRecentSection` 本来就会按名字在引擎表里查，查不到就跳过
///       （不给一颗点了没反应的格子），兜底已经有了；
///     · 跨机器恢复备份时，另一台机器上的引擎这台可能没有 —— 这种"不认识的
///       名字"留着不占位、也不报错，比"读配置时悄悄删掉用户的使用记录"温和；
///     · 名单本身有 200 条上限（`note_recent_engine`），不会无限长。
///
/// 只去重（保留最近那一次）是有意义的：`note_recent_engine` 写的时候已经去过，
/// 但手改配置文件 / 旧版本留下的重复项得在读的时候收一次。
pub fn normalize_recent(c: &mut Config) -> usize {
    let before = c.recent_engines.len();
    // 自后向前扫：同名的保留**最靠后**那一次（= 最近一次），前面的丢掉。
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::with_capacity(c.recent_engines.len());
    for name in c.recent_engines.iter().rev() {
        if name.trim().is_empty() {
            continue;
        }
        if seen.insert(name.clone()) {
            out.push(name.clone());
        }
    }
    out.reverse();
    c.recent_engines = out;
    before - c.recent_engines.len()
}
/// 一份配置里"算凭据"的字段此刻填了几项。
///
/// # 用途
///
/// 「备份」页要回答用户一个很实际的问题：**这份备份把哪些东西一起带走了**。
/// 凭据是最该被看见的那类（它们决定"这份备份泄露了我多少"），所以单独数出来。
///
/// # 为什么清单是写死的
///
/// 没有遍历"所有 String 字段"：那样会把 `hotkey`、语言、代理地址之类
/// 全数进来，数字看着大、实际没意义。凭据是会新增的（github_token 就是
/// v1.5.7 才有的），每次新增都该有人明确判断"它算不算凭据"——
/// 这个函数就是那个判断的落点。
///
/// map 那两组按**实际填了值的条目**数：空 map 和"填了一半"不该同分。
/// # 为什么百度那套要去重
///
/// 百度的 Key 有**两种存法**：老字段 `ocr_key` / `ocr_secret`（v1.3 之前），
/// 和新 map `ocr_keys` / `ocr_secrets`。老用户升级上来时老字段还在（读的时候
/// 会回退过去，见 main.rs 的 `ocr_creds`）。两边都数就会把"1 个百度 Key"
/// 报成 2 项 —— 用户看到数字对不上自己的记忆，反而会怀疑备份漏了东西。
pub fn secret_count(c: &Config) -> usize {
    let mut n = 0;
    for s in [&c.backup_password, &c.webdav_pass, &c.github_token] {
        if !s.trim().is_empty() {
            n += 1;
        }
    }
    // 百度在 map 里有条目就只认 map，老字段不重复计
    let baidu_in_map =
        c.ocr_keys.contains_key("baidu") || c.ocr_secrets.contains_key("baidu");
    if !baidu_in_map {
        for s in [&c.ocr_key, &c.ocr_secret] {
            if !s.trim().is_empty() {
                n += 1;
            }
        }
    }
    n += c.ocr_keys.values().filter(|v| !v.trim().is_empty()).count();
    n += c.ocr_secrets.values().filter(|v| !v.trim().is_empty()).count();
    n
}

/// 一份备份"值不值得用来恢复"的打分。**分数越高越完整**。
///
/// # 为什么需要打分（r92：这是"更新后所有设置归零"的最后一道防线）
///
/// 事故链条的最后一环：
///   1. `config.json` 损坏；
///   2. `load_backup_of` 按**文件名排序取最新**；
///   3. 而最新那份 `config.auto(...)` 恰好是**配置被清空之后**写下的
///      （设置全没了 → 程序用默认值保存了一次 → 生成一份"默认配置"备份）；
///   4. 于是"恢复"恢复的是一份空配置 —— 看起来恢复成功，实际什么都没救回来。
///
/// 用户看到的就是：更新完，一切设置都是默认值。
///
/// 所以恢复时不能只认"最新"，还要看"这份里有没有真东西"：
///   · 有自定义引擎 / OCR key / WebDAV 账号 / 收藏 —— 用户手工配过的证据，各加分；
///   · 全都没有 = 一份"默认配置"，**几乎肯定不是用户想要的**，分数接近 0。
///
/// 分数相同的，才按文件名（时间）新的优先。
fn backup_quality(c: &Config) -> i32 {
    let mut score = 0;
    if !c.custom_engines.is_empty() {
        score += 40;
    }
    if !c.ocr_key.trim().is_empty() {
        score += 20;
    }
    if !c.ocr_secret.trim().is_empty() {
        score += 10;
    }
    if !c.webdav_url.trim().is_empty() {
        score += 20;
    }
    if !c.webdav_user.trim().is_empty() {
        score += 10;
    }
    if !c.webdav_pass.trim().is_empty() {
        score += 10;
    }
    if !c.favorites.is_empty() {
        score += 25;
    }
    if !c.backup_password.trim().is_empty() {
        score += 5;
    }
    if !c.ai_matting_model.trim().is_empty() {
        score += 10;
    }
    if !c.overrides.is_empty() {
        score += 5;
    }
    if !c.apps.is_empty() {
        score += 15;
    }
    // 横条里含自定义引擎名 = 用户真配过的铁证（默认横条也有七八条，长度本身不算分）
    let names: std::collections::HashSet<&str> =
        c.custom_engines.iter().map(|e| e.name.as_str()).collect();
    if c.bar_list.iter().any(|n| names.contains(n.as_str())) {
        score += 15;
    }
    score
}


fn load_backup_of(path: &std::path::Path) -> Option<Config> {
    // 候选位置都试一遍：走到这里说明主文件已经坏了，此时还不知道用户把备份
    // 目录设到哪，只能都找 —— 找到哪个用哪个。
    //
    // 当前滚动备份叫 `config(YYYY-MM-DD HH-MM-SS).QuickAchieve`（用户要求：
    // 「文件名(详细时间).软件名后缀」，后缀用软件名也算一层防误认）。
    // 老名字（config.json.bak / config.before-webdav-*.json）继续兼容，
    // 升级上来的用户不至于丢掉上一份备份。
    // 候选顺序（先命中谁用谁）：
    //   ① 主文件**同目录**的最新滚动备份 `config(...).QuickAchieve`
    //      —— save_to 的 cfg.backup_dir 指向旁边时备份就落在这儿；
    //   ② 主文件同目录的老名 `config.json.bak`（旧版布局 / 测试手写备份）；
    //   ③ 数据目录（= 没设备份目录时的落点）的最新滚动备份；
    //   ④ 数据目录的老名 `config.json.bak`（老版遗留，升级用户兜底）。
    //
    // ⚠ ③④ 必须排在 ①② 后面：用户机器上数据目录躺着的那份老备份是**旧内容**，
    //   ①② 才和主文件同代。曾经把老 bak 排在最前，结果「截断恢复」恢复出的
    //   是一份陈配置（delay_ms 之类对不上），排查半天。
    //
    // 走到这里说明主文件已经坏了，此刻还不知道用户把备份目录设到哪，
    // 只能把可能的位置都找一遍 —— 找到哪个用哪个。
    let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let scan = |dir: &PathBuf| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.filter_map(|e| e.ok()) {
                let p = e.path();
                if p.is_file() && is_rolling_backup(&p) {
                    v.push(p);
                }
            }
        }
        v.sort();
        v
    };
    // ⚠ 两个目录**各自**取最新，不能混在一起 sort：混排后按整路径字符串比，
    //   完全可能把数据目录那份排到最后（Temp 的盘符/路径恰好更小），
    //   于是「同目录优先」名存实亡。
    let local_roll = scan(&parent);
    /* ⚠ 自定义备份目录也要扫。
     *
     * 旧代码这里是 `backup_dir_of(&Config::default())` —— 默认配置的
     * `backup_dir` 是空串，于是它恒等于"数据目录"，**永远扫不到用户自己设的
     * 备份目录**。而 `save_to` 写滚动备份时用的是 `backup_dir_of(cfg)`，
     * 也就是真按用户设的目录落盘。后果：用户设过备份目录之后，主文件一坏，
     * 候选位置全是空的，直接落回默认配置（用户的引擎排序/密钥/收藏全没了）。
     *
     * 正确做法：先把主文件里能读到的 `backup_dir` 抠出来（哪怕整份 JSON
     * 已经坏了，只要那个字符串还在就能救），再按它扫一遍。 */
    let bdir = configured_backup_dir(path)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| backup_dir_of(&Config::default()));
    let bdir_roll = if bdir != parent { scan(&bdir) } else { Vec::new() };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(newest) = local_roll.last() {
        candidates.push(newest.clone());
    }
    candidates.push(path.with_extension("json.bak"));
    if let Some(newest) = bdir_roll.last() {
        candidates.push(newest.clone());
    }
    if bdir != parent {
        candidates.push(bdir.join("config.json.bak"));
    }
    /* r92：**先把备份密码抠出来**，否则加密备份一个都读不了
     * （这正是"更新后所有设置归零"那次事故的真根因，详见
     *   `read_backup_config` 上面那段完整记录）。
     *
     * 三个来源，按可靠性排序：
     *   ① 主文件（哪怕已经坏了，只要 `backup_password` 字段还完好）；
     *   ② **任何一个能读成明文的备份**（老备份是明文，里面也存着密码）；
     *   ③ 都没有 —— 那就只救得了明文备份。
     *
     * ② 很重要：主文件被截断/损坏时密码字段往往正好丢了，
     *   而"上上次的明文备份"里还有密码 —— 有它就能解开最近那份加密备份。 */
    /* ① 优先读独立存档 —— 它不随 config.json 一起损坏 */
    let mut backup_pw = load_backup_password();
    if !backup_pw.is_empty() {
        crate::win::log("config: 从 backup.key 读到了备份密码");
    }
    /* ② 存档没有，再从（可能已损坏的）主文件里抠 */
    if backup_pw.is_empty() {
        backup_pw = configured_string(path, "backup_password").unwrap_or_default();
    }
    if backup_pw.is_empty() {
        for bak in &candidates {
            // 只从**能当明文解析**的备份里抠（密文备份抠不出来）
            if let Ok(s) = std::fs::read_to_string(bak) {
                if !crate::crypto::looks_encrypted(&s) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                        if let Some(p) = v.get("backup_password").and_then(|x| x.as_str()) {
                            if !p.trim().is_empty() {
                                backup_pw = p.trim().to_string();
                                crate::win::log(&format!(
                                    "config: 从备份 {} 里找到了备份密码",
                                    bak.display()
                                ));
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    if !backup_pw.is_empty() {
        crate::win::log("config: 拿到备份密码，加密备份可以尝试解密恢复了");
    } else {
        crate::win::log("config: 没拿到备份密码 —— 加密备份无法解开");
    }

    /* ══════════════════════════════════════════════════════════════════
     * r93：**默认恢复最新一份**，只在"疑似被清空"时才往回找
     *
     * 用户原话：「备份肯定是要恢复最新的呀，这个逻辑就不能变，但要多一个
     *   检测环节，如果确实是手动操作，从而使得备份内容减少，那这应该就是
     *   正常的，而不是说一刀切看什么最多恢复什么。」
     *
     * r92 我为了修"恢复出空配置"，改成"按完整度挑最高分"—— 那是**矫枉过正**：
     * 用户手动删掉几个引擎、清空收藏，本来是最新状态，却被恢复成一份
     * "内容更多但更旧"的备份。这是错的。
     *
     * 正确逻辑（两层）：
     *   ① **默认取最新那份**（文件名含时间戳，字典序即时间序）；
     *   ② **异常检测**：只有当最新那份"看起来被清空了"（见 `looks_wiped`）
     *      才往回退到最近一份正常的。手动删减**不算**被清空 —— 判据是
     *      "有没有残留的用户配置痕迹"，不是"内容多少"。
     * ══════════════════════════════════════════════════════════════════ */
    let mut readable: Vec<(String, std::path::PathBuf, Config)> = Vec::new();
    for bak in candidates {
        if let Some(c) = read_backup_config(&bak, &backup_pw) {
            let name = bak.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
            crate::win::log(&format!(
                "config: 候选备份 {name}（完整度 {}）",
                backup_quality(&c)
            ));
            readable.push((name, bak, c));
        }
    }
    if readable.is_empty() {
        crate::win::log("config: 所有候选备份都读不出来，只能落回默认配置");
        return None;
    }
    /* 从新到旧。⚠ **必须把 `config.json.bak` 永远压在最后**：
     *
     * 候选来自三个没有统一命名前缀的族 ——
     *   ① 滚动备份 `config.auto(<时间>).QuickAchieve`（上面的注释要求它排第一）；
     *   ② 老版遗留的 `config.json.bak`（注释要求它"最后兜底"）；
     *   ③ 备份目录里的同类两份。
     * 而"字典序 = 时间序"**只在同一前缀族内部成立**：`config.json.bak` 第 7 个
     * 字符是 'j'，`config.auto(` 是 'a'，降序时 .bak 恒赢；对 `config(...)` 族
     * 同理（第 6 个字符 '.' > '('）。
     *
     * 于是"最新"永远是那份**没有时间戳的老 bak**，把真正最新的滚动备份挤掉 ——
     * 正是 4011 行注释里记录过的那次事故（"截断恢复恢复出的是一份陈配置"）。
     * 按"是不是老 bak"先分组、组内再按名字降序，两条约束同时成立。 */
    readable.sort_by(|a, b| {
        let legacy = |n: &str| n.starts_with("config.json.bak");
        legacy(&a.0).cmp(&legacy(&b.0)).then_with(|| b.0.cmp(&a.0))
    });
    let newest = readable.remove(0);

    /* ② 异常检测：最新那份像不像"被清空了"？ */
    if looks_wiped(&newest.2) {
        if let Some((name, _, c)) = readable.into_iter().find(|(_, _, c)| !looks_wiped(c)) {
            crate::win::log(&format!(
                "config: 最新备份 {} 疑似被清空（没有任何用户配置痕迹），\
                 回退到更早的 {name}（完整度 {}）",
                newest.0,
                backup_quality(&c)
            ));
            return Some(c);
        }
        crate::win::log("config: 所有备份都没有用户配置痕迹，用最新那份");
        return Some(newest.2);
    }

    crate::win::log(&format!(
        "config: 从 {} 恢复最新一份（完整度 {}）",
        newest.1.display(),
        backup_quality(&newest.2)
    ));
    Some(newest.2)
}

/// 一份配置看起来**像不像是"被清空了"**（而不是用户手动删减）。
///
/// # 为什么要区分这两件事
///
/// 用户可能自己删掉几个引擎、清空收藏夹 —— 那是**正常操作**，
/// 备份就该忠实记录这个状态，恢复时也该用最新的。
///
/// 但如果是配置损坏/程序 bug 导致的"一切归零"，就必须救回来。
///
/// # 判据：看有没有**残留痕迹**
///
///   · 手动删减 → 总有痕迹：`overrides` 里还留着某个引擎的图标、
///     `fav_panel_sizes` 里还留着某个收藏目录的尺寸、`url_overrides`
///     里还有自定义 URL、`recent_engines` 里还有用过的引擎……
///   · 意外清空 → 这些**一次性全没了**（都在同一个配置文件里，一起被默认值覆盖）。
///
/// 所以：**有痕迹 = 手动删的（正常）；零痕迹 = 被清空的（异常）**。
/// 注意这跟"内容多少"无关 —— 删到只剩一个引擎但留着它的图标，就是正常的。
///
/// ⚠ r94：`bar_list` 也要算痕迹 —— 有一种"只有横条被改过"的用户：
///   他不动引擎库、不设收藏、不填 OCR/WebDAV，只是把内置引擎在横条上
///   删几个、挪个位置。这种人如果只按上面那些字段判，会被当成"被清空"，
///   于是恢复出一份**更旧**的横条排列 —— 正是用户明令禁止的"一刀切".
///   判据用"和默认排列不一样"（不是"非空"：`bar_list` 永远非空）。
/// 这一份 `bar_list` 是不是"默认横条"（**允许带我们自己补的哨兵**）。
///
/// # 为什么需要这个函数（v2.23.37 抓到的假阴性）
///
/// `looks_wiped` 原来直接拿 `c.bar_list != DEFAULT_BAR` 当"用户定制过"的证据。
/// 但迁移代码（`ensure_img_bar_sentinel` / `ensure_trans_bar_sentinel`）
/// 会往**任何**配置里补 `@img` / `@trans` —— 包括一份刚出厂的默认配置。
/// 于是：
///
///   ① 用户 `config.json` 损坏 → 挑"最新那份备份"恢复；
///   ② 那份最新备份其实是某次"默认配置"跑出来的（完整度 0）；
///   ③ 它因为被补过哨兵，`looks_wiped` 判成"没被清空" → 直接拿它恢复；
///   ④ **用户的引擎 / 收藏 / 密钥全丢**，备份目录里明明还有完整的历史备份。
///
/// 现在把 `@` 开头的哨兵剔掉再比：只剩默认那几项 → 判定为默认横条。
fn bar_list_is_defaultish(list: &[String]) -> bool {
    let kept: Vec<&String> = list.iter().filter(|s| !s.starts_with('@')).collect();
    if kept.len() != DEFAULT_BAR.len() {
        return false;
    }
    kept.iter().zip(DEFAULT_BAR.iter()).all(|(a, b)| a.as_str() == *b)
}

/// v2.23.37：**默认配置被迁移代码补过哨兵之后，仍然要认成"被清空"**。
///
/// 这是实测抓到的假阴性：`looks_wiped` 原来把 `bar_list != DEFAULT_BAR`
/// 当成"用户定制过"，而 `ensure_img_bar_sentinel` / `ensure_trans_bar_sentinel`
/// 会往任何配置里补 `@img` / `@trans` —— 于是一份**刚出厂的默认配置**
/// 也被判成"有用户痕迹"，校验失效。
///
/// 后果很具体：用户 config.json 损坏 → 挑"最新备份" → 那份其实是默认配置 →
/// 直接拿它恢复 → 引擎/收藏/密钥全丢，而备份目录里还有完整的历史备份。
#[test]
fn 默认横条补过哨兵仍算默认() {
    let mut cfg = Config::default();
    assert!(looks_wiped(&cfg), "出厂默认配置必须算 wiped");

    // 迁移补哨兵（真机上启动就会发生）之后，仍然要算默认
    cfg.bar_list.push("@img".to_string());
    cfg.bar_list.push("@trans".to_string());
    assert!(
        looks_wiped(&cfg),
        "只多了我们自己的 @ 哨兵，仍然必须算 wiped（否则恢复会挑中空配置）"
    );

    // 真的定制了才算有痕迹
    let mut custom = cfg.clone();
    custom.bar_list.insert(0, "百度".to_string());
    assert!(!looks_wiped(&custom), "用户真加了一颗引擎就算有痕迹");

    // 分隔线也是用户定制（不是 @ 哨兵），不能被当成默认
    let mut sep = Config::default();
    sep.bar_list.push("—".to_string());
    assert!(!looks_wiped(&sep), "分隔线是用户定制");
}
fn looks_wiped(c: &Config) -> bool {
    let has_traces = !c.custom_engines.is_empty()
        || !c.overrides.is_empty()
        || !c.url_overrides.is_empty()
        || !c.favorites.is_empty()
        || !c.fav_panel_sizes.is_empty()
        || !c.ai_suffixes.is_empty()
        || !c.ocr_key.trim().is_empty()
        || !c.ocr_secret.trim().is_empty()
        || !c.webdav_url.trim().is_empty()
        || !c.webdav_user.trim().is_empty()
        || !c.backup_password.trim().is_empty()
        || !c.ai_matting_model.trim().is_empty()
        || !c.apps.is_empty()
        || !c.recent_engines.is_empty()
        || !bar_list_is_defaultish(&c.bar_list);
    !has_traces
}

/* ══════════════════════════════════════════════════════════════════════
 * r92：从**加密**备份里恢复（这是"更新后数据全丢"那次的真根因修复）
 *
 * ## 事故经过
 *
 * 用户报：「这次更新基本上就把一切软件设置都恢复了默认设置」——
 * OCR key / WebDAV 账号密码 / 收藏夹 / 自定义引擎 / AI 模型选择全没了。
 *
 * 查下来是一条**恢复链断在半路**：
 *   1. `config.json` 某次损坏（`preserve_broken` 留了档，证据是
 *      `config.broken(2026-10-20 12-22-12).QuickAchieve`）；
 *   2. `load_backup_of` 去找滚动备份，逐个 `serde_json::from_str::<Config>`；
 *   3. 但用户**设了备份密码**，滚动备份里躺着的是 `{"qsEnc":1,"kdf":...}`
 *      这种**密文信封** —— 明文解析必然失败；
 *   4. 所有候选全部失败 → `None` → **落回 `Config::default()`** →
 *      用户所有设置归零。
 *
 * ## 为什么以前没暴露
 *
 * 没设备份密码的人，滚动备份是明文，这条链能走通。**设了密码的人，
 * 反而失去了自动恢复能力** —— 加密本来是保护，结果成了数据丢失的帮凶。
 *
 * ## 修法
 *
 * 解析失败时，**再试一次解密**（用配置里的 `backup_password`）。
 * 密码从哪来？主文件坏了就读不出来 —— 所以这里也支持从**候选备份自己**
 * 里抠（备份里也存着 `backup_password`，前提是那份能解开……鸡生蛋问题）。
 * 实际可行的做法：先用**已知的**密码试（调用方传入），拿不到就用空密码
 * 试一次（未加密的备份走这条），最后才放弃。
 *
 * ⚠ 这是"尽力而为"：密码本身丢了就真救不回来（那正是加密的意义）。
 *   但**只要密码还在**（比如主文件只是尾部截断、密码字段完好），就能恢复。
 * ══════════════════════════════════════════════════════════════════════ */

/// 从一个备份文件里读出 `Config`：**先按明文，失败再按密文解**。
///
/// `password` 是用户设的备份密码（可能为空 = 没设过，那就只走明文）。
///
/// 返回 `None` 的三种情形：文件读不出 / 明文与密文都解析不了 / 密文密码不对。
pub fn read_backup_config(path: &std::path::Path, password: &str) -> Option<Config> {
    let s = std::fs::read_to_string(path).ok()?;

    /* ⚠⚠ r92 关键修正：**先判密文，再试明文**。
     *
     * 原来的顺序是"先试明文解析"，这是致命的：
     * `Config` 结构体整个带 `#[serde(default)]`，所以
     * `serde_json::from_str::<Config>` 对 `{"qsEnc":1,"data":"...","kdf":...}`
     * 这种**密文信封会"解析成功"** —— 未知字段被忽略，其余字段全取默认值。
     *
     * 后果：一份完好的加密备份被当成"解析成功但内容是全默认"，
     * 于是恢复出一份空配置 —— 用户看到的就是"更新后所有设置归零"。
     *
     * 所以必须**先看它是不是密文信封**，是就只走解密这条路。
     *
     * v1.4.0：`unseal` 已经把两种信封（密码 / DPAPI）都收了口 ——
     * 这里不再自己判 kdf，交给它按信封版本选钥匙。 */
    if crate::crypto::looks_encrypted(&s) {
        return match crate::crypto::unseal(&s, password) {
            Ok(plain) => match serde_json::from_str::<Config>(&plain) {
                Ok(c) => {
                    crate::win::log(&format!(
                        "config: {} 是加密备份，已解开（完整度 {}）",
                        path.display(),
                        backup_quality(&c)
                    ));
                    Some(c)
                }
                Err(e) => {
                    crate::win::log(&format!(
                        "config: {} 解密成功但内容不是有效配置（{e}）",
                        path.display()
                    ));
                    None
                }
            },
            Err(e) => {
                crate::win::log(&format!(
                    "config: {} 解密失败（{e}）—— 密码不对或文件损坏",
                    path.display()
                ));
                None
            }
        };
    }

    // ② 明文（没设密码的备份、或老版本留下的）
    serde_json::from_str::<Config>(&s).ok()
}

/// 从**可能已经损坏**的 config.json 里抠出 `backup_dir`。
///
/// 为什么单独写一个"只读一个字段"的函数：`load_backup_of` 被调用的前提就是
/// 整份文件已经解析不了（严重损坏），这时候 `serde_json::from_str::<Config>`
/// 必然失败 —— 但用户设的备份目录只是一段普通字符串，多半还完好地躺在文件里。
/// 只解析成 `serde_json::Value`（对多余/缺失字段宽容得多），取一个键即可。
///
/// 取不到（文件读不出、不是 JSON、字段为空）→ None，调用方回落默认目录。
fn configured_backup_dir(path: &std::path::Path) -> Option<String> {
    /* ① 老格式明文配置里能直接抠出来；
     * ② v1.4.0 起 config.json 是密文信封，抠不出来 —— 用 sidecar。 */
    configured_string(path, "backup_dir").or_else(read_backup_dir_hint)
}

/// 从（可能损坏的）配置里抠出**任意一个字符串字段**。
///
/// 泛化自 `configured_backup_dir` —— r92 需要 `backup_password` 走同一套
/// "整份解析失败也要把这一小段捞出来"的逻辑：加密备份能不能恢复，全看
/// 这个密码能不能从坏文件里捞出来。
///
/// 两级兜底：① 整份当 `serde_json::Value` 解析（对多余/缺失字段很宽容）；
/// ② 纯字符串搜索 `"key" : "..."`（应对截断 / 尾部半损）。
fn configured_string(path: &std::path::Path, key_name: &str) -> Option<String> {
    let s = std::fs::read_to_string(path).ok()?;
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
        if let Some(d) = v.get(key_name).and_then(|x| x.as_str()) {
            let d = d.trim();
            if !d.is_empty() {
                return Some(d.to_string());
            }
        }
    }
    // 截断 / 半损：退回字符串搜索 `"key"\s*:\s*"..."` 的第一处
    let key = format!("\"{key_name}\"");
    let i = s.find(&key)?;
    let rest = s[i + key.len()..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let d = rest[..end].trim();
    if d.is_empty() {
        None
    } else {
        Some(d.to_string())
    }
}

/// 是不是「滚动备份」—— save_to 每次保存时留下的那一份。
/// 名字形如 `config(2026-10-12 06-30-37).QuickAchieve`。
fn is_rolling_name(name: &str) -> bool {
    name.starts_with("config.auto(") && backup_name_has_ext(name)
}

pub fn is_rolling_backup(p: &std::path::Path) -> bool {
    p.file_name().and_then(|s| s.to_str()).map(is_rolling_name).unwrap_or(false)
}

/// 旧版 QuickSearch 留下的「坏配置 / 被清空配置」存档，也属于配置备份一族。
/// 用户口径是「只留最近 10 份，其他都删掉」，这些同样按时间参与淘汰。
fn is_legacy_dump(name: &str) -> bool {
    (name.starts_with("config.broken(") || name.starts_with("config.wiped("))
        && backup_name_has_ext(name)
}

/// 备份目录里「算一份备份」的文件名（滚动 / 立即 / 恢复前快照 / 旧版存档）。
pub fn is_backup_name(name: &str) -> bool {
    is_rolling_name(name) || is_manual_backup(name) || is_snapshot(name) || is_legacy_dump(name)
}

/// 是不是「立即备份」产生的备份文件（本地与云端同名的那一族）。
///
/// 老版本里滚动备份也叫这个名字，所以老用户的目录里会留下几份 ——
/// 它们内容上就是完整的配置备份，**照常当备份认**，由「仅保留最近 N 份」清理。
pub fn is_manual_backup(name: &str) -> bool {
    name.starts_with("config(") && backup_name_has_ext(name)
}

/// 「恢复之前留的本机快照」—— 恢复云端之前（`stash_local_config`）和
/// **恢复本地备份之前**（`stash_before_restore`，v1.4.1）都留一份。
///
/// 只认前缀：新名字是 `config.before-*(时间).QuickAchieve`，
/// 老版本还留过 `config.before-webdav-*.json`，两种都得算进来。
pub fn is_snapshot(name: &str) -> bool {
    name.starts_with("config.before-")
}

/// 备份目录里最多留几份：滚动 + 立即 + 恢复前快照，**合起来**算。
///
/// 用户口径（v2.23.121）：「只保留最近的 10 份，其他的就都删掉。」
/// 旧版本按"完整度"保护高价值备份，结果目录只增不减（203 份 / 63 MB）。
pub const MAX_BACKUPS: usize = 10;

/// 按时间只留最新 `keep` 份备份，其余删除；返回删掉的份数。
///
/// 只认备份族的三种文件名：
///   · `config.auto(...)` —— 每次保存的滚动备份；
///   · `config(...)` —— 「立即备份」/ WebDAV 同步在本地留的那份；
///   · `config.before-*` —— 恢复前快照。
/// 用户自己放进备份目录的其它文件一概不碰。
///
/// 排序只看文件名里的时间戳（`YYYY-MM-DD HH-MM-SS`，零填充），不读内容、
/// 不解密 —— 所以旧密码加密、本进程读不出来的备份同样按时间淘汰。
fn backup_stamp_of(name: &str) -> &str {
    name.split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(stamp, _)| stamp)
        .unwrap_or(name)
}

pub fn prune_backups(dir: &std::path::Path, keep: usize) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_backup_name(name) {
            files.push((name.to_string(), p));
        }
    }
    if files.len() <= keep {
        return 0;
    }
    /* ⚠ 不能直接按整个文件名排序：`config(...)` 与 `config.auto(...)`
     * 前缀不同，先按前缀分组就会把"最新的一份手动备份"排在"最旧的滚动备份"
     * 后面。时间戳都在括号里，按括号内那一段排才是真正的时间序。 */
    files.sort_by(|a, b| backup_stamp_of(&b.0).cmp(backup_stamp_of(&a.0))); // 新 → 旧
    let mut removed = 0usize;
    for (name, p) in files.into_iter().skip(keep) {
        match std::fs::remove_file(&p) {
            Ok(()) => {
                crate::win::log(&format!("config: 备份超过 {keep} 份，清掉最旧的 {name}"));
                removed += 1;
            }
            Err(e) => crate::win::log(&format!("config: 清不掉旧备份 {name}：{e}")),
        }
    }
    removed
}

/// 把坏内容留档，别直接覆盖掉 —— 用户还能手工捞。
///
/// ⚠ v1.4.0：留档也**必须加密**。坏文件里可能是明文（老版本）也可能是密文；
///   明文那份如果原样写到 `.bad-N`，等于在磁盘上又留了一份明文用户数据。
///   所以：已经是密文就原样留，明文就先封再留（封不了就干脆不留 —— 宁可
///   少一份排查材料，也不能违反"不留明文"）。
fn preserve_broken(path: &std::path::Path, text: &str) {
    let body = if crate::crypto::looks_encrypted(text) {
        text.to_string()
    } else {
        match crate::crypto::seal(text, &load_backup_password()) {
            Ok(t) => t,
            Err(e) => {
                crate::win::log(&format!("config: 坏配置留档失败（加密不了：{e}），不写明文"));
                return;
            }
        }
    };
    for i in 0..9 {
        let mut p = path.to_path_buf();
        p.set_file_name(format!(
            "{}.bad-{}",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("config.json"),
            i + 1
        ));
        if !p.exists() {
            let _ = std::fs::write(&p, body.as_bytes());
            crate::win::log(&format!("config: 坏配置已留档（加密）{}", p.display()));
            return;
        }
    }
}

/* ══════════════════════════════════════════════════════════════════════
 * v3.0.3：配置写盘异步化 + 去抖（H1）
 *
 * 以前每次 `save()` 都在**调用它的那个线程**上把整条链跑完：
 *   序列化（几十 KB JSON）→ AES-256-GCM 加密两遍 → 写主文件 → 写滚动备份
 *   → 读备份目录、排序、删旧份。
 * 而 60 多处调用里有 52 处是**攥着 `cfg.lock()` 在主线程上**跑的（设置页拖
 * 滑块、连点开关、横条换引擎……）。磁盘慢一点、杀软扫一次、网盘占用一下，
 * 主线程就冻住几十到几百毫秒 —— 用户看到的是"点下去界面卡一下"。
 *
 * 现在拆成两半：
 *   · 调用线程只做一件事：把配置**克隆**一份塞进下面的槽里（微秒级）；
 *   · 一个专职写盘线程把槽里**最新**的那份落盘。
 *
 * 三个关键性质，缺一个就会出事：
 *   1. **去抖合并**：200ms 内来的多份快照只有最后一份会被写。拖滑块时
 *      一秒能产生几十次 `save()`，以前就是几十次加密 + 几十次写盘 + 几十份
 *      滚动备份；现在合成一次。
 *   2. **同步写盘是权威**：`save()`（同步版）先 `drain_writer()` —— 丢掉排队
 *      中的旧快照，并等写盘线程把手头那份写完 —— 再自己写。否则"用户刚从
 *      备份恢复 → 同步写盘成功 → 写盘线程回头把 200ms 前的旧快照覆盖上去"
 *      会把恢复结果悄悄回滚。
 *   3. **退出 / 读盘前必须 flush**：任何"马上要读 config.json"的路径（退出
 *      前、拍恢复前快照、判断"配置有没有变过"）都要先 `flush_saves()`，
 *      否则读到的是 200ms 前的旧文件。
 *
 * ⚠ 探针模式（`PROBE`）与"主文件解不开"（`is_locked()`）**不走这条路**，
 *   照旧同步：诊断工具要的是磁盘状态确定，锁写时压根不该写。
 * ══════════════════════════════════════════════════════════════════════ */

/// 去抖窗口。取值理由：低于 100ms 时拖滑块仍会写出好几份，高于 500ms 时
/// "改完立刻关窗口"的风险窗口太大。200ms 是个能同时满足两头的折中。
const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);

/// 调用方对写盘线程的紧急程度。
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Want {
    /// 正常：等一个去抖窗口，把后续改动一起带上。
    #[default]
    Debounce,
    /// 立刻写（退出前 / 要读磁盘前）：跳过等待。
    Flush,
    /// 丢掉排队中的快照，只等写盘线程把手头那份写完（同步写盘前调）。
    Drain,
}

/// 写盘线程的状态槽。三个字段就够：
///   · `pending` —— 最新一份待写的快照（后来的顶掉前面的，天然去抖）；
///   · `busy`    —— 写盘线程正在落盘（`flush` / `drain` 要等它变成 false）；
///   · `want`    —— 见 `Want`。
struct Slot {
    pending: Option<Config>,
    busy: bool,
    want: Want,
}

static SLOT: std::sync::Mutex<Slot> = std::sync::Mutex::new(Slot {
    pending: None,
    busy: false,
    want: Want::Debounce,
});
static SLOT_CV: std::sync::Condvar = std::sync::Condvar::new();
/// 写盘线程起过没有（`OnceLock` 语义，但用原子量写起来更直白）。
static WRITER_ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// 当前线程是不是写盘线程自己。它调 `save_to` 而不是 `save()`，所以理论上
    /// 永远不会走到 `drain_writer()`；这个标记只是防止将来有人在写盘路径里
    /// 误调 `save()` 时**自己等自己**（那会永久死锁，而不是报错）。
    static IS_WRITER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn lock_slot() -> std::sync::MutexGuard<'static, Slot> {
    SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// 写盘线程的目标路径。生产恒为 `config_path()`；测试可以临时改指到临时目录，
/// 这样"去抖 + 合并 + flush"整条链能真跑一遍而不碰用户的真实配置。
#[cfg(test)]
static WRITER_TARGET: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn writer_target() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(p) = WRITER_TARGET
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return p;
        }
    }
    config_path()
}

/// 写盘线程主循环。起来之后**永不退出**（进程级单例，退出由 OS 回收）。
fn writer_loop() {
    IS_WRITER.with(|f| f.set(true));
    loop {
        let cfg = {
            let mut st = lock_slot();
            // ① 等到有活干。
            while st.pending.is_none() {
                st = SLOT_CV.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            // ② 去抖：没人喊"立刻写"就再等一个窗口，期间来的新快照会顶掉旧的。
            if st.want == Want::Debounce {
                let deadline = std::time::Instant::now() + DEBOUNCE;
                loop {
                    let now = std::time::Instant::now();
                    if now >= deadline || st.want != Want::Debounce {
                        break;
                    }
                    let left = deadline - now;
                    st = SLOT_CV
                        .wait_timeout(st, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            }
            // ③ 取走最新的一份。`drain_writer()` 可能已经把它清了 —— 那就空手
            //    回去接着等（**不能**在这里置 busy，否则会永远没人来清）。
            match st.pending.take() {
                Some(c) => {
                    st.busy = true;
                    c
                }
                None => continue,
            }
        };
        // ④ 真正落盘。持锁外做，不挡 `save_deferred` 继续往槽里塞新快照。
        let ok = save_to(&writer_target(), &cfg);
        if ok {
            clear_save_error();
        }
        // ⑤ 收工：叫醒所有在等"写完了"的调用方。
        let mut st = lock_slot();
        st.busy = false;
        if st.pending.is_none() {
            st.want = Want::Debounce;
        }
        SLOT_CV.notify_all();
    }
}

/// 存配置（**异步去抖版**）—— 设置改动走这条。
///
/// 调用线程只克隆一份配置放进槽里就返回，序列化 / 加密 / 写盘 / 备份轮转
/// 全部交给写盘线程。返回值是 `()`：落盘成功与否要等 200ms 之后才知道，
/// 这里给不出承诺；真失败时 `note_save_error` 照样会弹托盘气泡 + 写日志。
///
/// ⚠ 调用方**必须攥着 `cfg.lock()`** 调它（现有 52 处都是）：只有那样，
/// "克隆顺序"才等于"配置被改的顺序"，槽里留着的才一定是最新状态。
///
/// ⚠ 探针模式与锁写状态照旧走同步 `save()`。
pub fn save_deferred(cfg: &Config) {
    if crate::PROBE.load(Ordering::SeqCst) || is_locked() {
        save(cfg);
        return;
    }
    if !WRITER_ON.load(Ordering::SeqCst)
        && WRITER_ON
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    {
        let spawned = std::thread::Builder::new()
            .name("qs-config-writer".into())
            .spawn(writer_loop);
        if spawned.is_err() {
            // 起不来就退回同步（`WRITER_ON` 已经置 true，不会再试第二次，
            // 免得每次保存都白起一次线程）。
            WRITER_ON.store(false, Ordering::SeqCst);
            save(cfg);
            return;
        }
    }
    let mut st = lock_slot();
    st.pending = Some(cfg.clone());
    SLOT_CV.notify_all();
}

/// 把排队中的快照**立刻**写掉，并等它写完。退出前、以及任何"马上要读
/// config.json"的路径（拍恢复前快照、判断配置有没有变过）都必须先调它。
pub fn flush_saves() {
    if IS_WRITER.with(|f| f.get()) {
        return;
    }
    let mut st = lock_slot();
    st.want = Want::Flush;
    SLOT_CV.notify_all();
    while st.pending.is_some() || st.busy {
        st = SLOT_CV.wait(st).unwrap_or_else(|e| e.into_inner());
    }
    st.want = Want::Debounce;
}

/// panic 现场专用的 best-effort flush（v3.0.6）。
///
/// # 为什么不能直接在 panic hook 里调 `flush_saves()`
///
/// `flush_saves()` 有两处"无限等"，在 panic 现场都可能变成**进程挂死**：
///
///   ① `lock_slot()` 里的 `SLOT.lock()` —— panic 可能就发生在**正攥着这把锁**的
///      帧里（`save_deferred` / `flush_saves` / `writer_loop` 内部都可能 panic）。
///      `std::sync::Mutex` **不是可重入的**，同一线程再 `lock()` 一次就是永久
///      死锁：进程既不退出也不 abort，用户看到的是"程序卡住不动、点什么都没反应"。
///      **那比丢掉 200ms 的配置严重得多**，所以这里用 `try_lock`。
///   ② `while ... { SLOT_CV.wait(st) }` —— 写盘线程自己卡住（磁盘忙 / Argon2id
///      派生慢 / 杀毒软件拦）时无限等。这里用 `wait_timeout` 封顶。
///
/// # 三个"绝不"的口径
///
///   · 绝不阻塞在锁上（`try_lock`）：拿不到就**放弃这次 flush**，
///     槽里的 `pending` 还在，写盘线程闲下来照样会写。
///   · 绝不无限等写盘线程（`PANIC_FLUSH_BUDGET` 封顶）：超时就把 `want` 还原成
///     `Debounce` 直接返回，panic 流程继续走（进程该退就退）。
///   · 绝不 panic：panic hook 里再 panic = 直接 abort 且丢掉 panic 信息，
///     所以这里没有任何 `unwrap` / 算术溢出 / 索引越界。
///
/// # 为什么中毒（Poisoned）还要继续
///
/// 槽被中毒恰恰说明"有线程 panic 时正攥着它" —— 而 `pending` 里躺着的就是
/// 用户刚改完、最该救的那份配置。所以 `Poisoned` 要 `into_inner()` 继续用，
/// 只有 `WouldBlock`（锁真被别人/自己攥着）才放弃。
pub fn flush_saves_for_panic() {
    if IS_WRITER.with(|f| f.get()) {
        // 写盘线程自己 panic：它正在 `save_to` 里，等自己写完是死锁。
        return;
    }
    let mut st = match SLOT.try_lock() {
        Ok(g) => g,
        // 中毒 = 某个线程 panic 时正攥着它。槽里的 pending 正是要救的东西，继续。
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        // 锁被别人（或本线程自己）攥着：宁可少写这一次，也不能把 panic 变成挂死。
        //
        // ⚠ v3.0.7（L9）：原来这里是**裸 `return`、零日志**。那意味着
        // "panic 时锁被别人攥着 → 这次 flush 被放弃 → 用户刚改完、最多 200ms 的
        // 配置改动丢了"在日志里**一个字都没有** —— 事后排查"我的设置怎么没存上"
        // 时完全无从下手。补一行日志把这件事说出来。
        //
        // ⚠⚠ 必须用 `log_sync` 而不是 `log`：这条日志是在 **panic hook** 里打的，
        // 进程大概率马上退出。`win::log` 走的是异步队列（`try_send`，队列满就直接
        // 丢）—— `log_sync` 的 doc 明说这种场景"走队列这一行会直接丢"。用 `log`
        // 等于把这条"我丢了你 200ms 配置"的关键线索赌在一个马上要消失的进程里。
        Err(std::sync::TryLockError::WouldBlock) => {
            crate::win::log_sync(
                "config: panic 现场 flush 被放弃（SLOT 锁被占用）—— \
                 排队中的待写配置可能丢失（最多 200ms 内的改动）",
            );
            return;
        }
    };
    st.want = Want::Flush;
    SLOT_CV.notify_all();
    let deadline = std::time::Instant::now() + PANIC_FLUSH_BUDGET;
    while st.pending.is_some() || st.busy {
        let now = std::time::Instant::now();
        if now >= deadline {
            break;
        }
        let left = deadline - now;
        st = SLOT_CV
            .wait_timeout(st, left)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    // 无论有没有写完都还原：留着 `Flush` 会让写盘线程此后每次都跳过 200ms 去抖，
    // 那不是我们要的（panic 之后进程大概率就退了，但万一被 catch 住继续跑呢）。
    st.want = Want::Debounce;
}

/// panic 现场 flush 的最长等待（v3.0.6）。
///
/// 300ms 的由来：正常一次写盘（Argon2id 派生 + AES-GCM + 原子写）在本机是
/// 几十毫秒量级；300ms 足够覆盖"写盘线程正卡在最后一步"，又不至于让用户
/// 觉得"点了没反应"（panic 之后本来就要退出）。
const PANIC_FLUSH_BUDGET: std::time::Duration = std::time::Duration::from_millis(300);

/// 丢掉排队中的快照，并等写盘线程把手头那份写完。
///
/// 同步 `save()` 之前必须调：否则写盘线程可能在同步写盘**之后**把 200ms 前
/// 的旧快照覆盖上去 —— 用户刚恢复完备份就被悄悄回滚。
fn drain_writer() {
    if IS_WRITER.with(|f| f.get()) {
        return;
    }
    let mut st = lock_slot();
    st.pending = None;
    st.want = Want::Drain;
    SLOT_CV.notify_all();
    while st.busy || st.pending.is_some() {
        st = SLOT_CV.wait(st).unwrap_or_else(|e| e.into_inner());
    }
    st.want = Want::Debounce;
}

/// 存配置（**同步版**）—— 需要立刻知道成败、或需要磁盘上马上就是新内容时用。
///
/// 改了「先写临时文件 → 换名覆盖」，而不是直接往目标文件写。
///
/// 直接写的坏处是：写到一半进程被杀 / 断电，磁盘上就留下半截 JSON，
/// 下次启动 `load()` 解析失败 → 用户配置全丢。写临时文件再 rename 的话，
/// 崩溃只会留下一份 `.tmp` 垃圾，正式文件始终是完整的上一版。
///
/// 另外每次成功保存都顺手留一份滚动备份（`config(时间).QuickAchieve`），
/// 供上面 `load()` 的兜底路径使用。
pub fn save(cfg: &Config) -> bool {
    /* 同步写盘是"最新真相"：先把写盘线程手头/排队的旧快照清干净，
     * 否则它会在我们写完之后回头覆盖。 */
    drain_writer();
    let ok = save_to(&config_path(), cfg);
    if ok {
        // 这次写成功了就把"上次失败"的标记清掉 —— 界面上的红条不能一直挂着。
        clear_save_error();
    }
    ok
}

/// `save` 的可注入版本（测试专用，理由同 `load_from`）。
/// 这次运行里"保存失败"的说明。
///
/// 以前保存失败**只写日志**：用户改了设置，界面上立刻生效（改的是内存），
/// 磁盘上什么都没变 —— 重启就回滚，而他一直以为自己设好了。
/// 磁盘满、目录只读、网盘占用、杀软拦写入都会走到这条路。
///
/// 现在第一次失败就弹一个托盘气泡说明原因（不弹第二次，免得每敲一个设置
/// 就弹一次），同时照旧写日志。
static SAVE_ERR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// 这次运行里"保存失败"的原因（空 = 没失败）。
///
/// 界面（设置页 / 诊断）要能读到**具体原因**，而不是只知道"失败了"。
pub fn last_save_error() -> String {
    SAVE_ERR
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

/// 清掉"保存失败"的标记（用户把磁盘腾出来、修好权限之后调一次）。
pub fn clear_save_error() {
    if let Ok(mut g) = SAVE_ERR.lock() {
        g.clear();
    }
}

fn note_save_error(where_: &str) {
    let mut g = match SAVE_ERR.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if !g.is_empty() {
        return; // 已经报过了，别每改一个设置就弹一次
    }
    *g = where_.to_string();
    crate::win::log(&format!("config: ⚠ 保存失败：{where_}"));
    crate::trayhost::balloon(
        "设置没能保存到磁盘",
        &format!("{where_} —— 这次改动重启后会回滚。检查一下磁盘是否已满、目录是否只读。"),
    );
}


/// 原子写：先写同目录的临时文件，再 rename 覆盖（失败时尽量清理临时文件）。
///
/// 所有"用户看得见、以后还要读回来"的文件（备份、导出、快照）都该走它 ——
/// 裸 `fs::write` 半途失败会留下一个**名字合法、内容半截**的文件，
/// 它会被当成正常文件进清单、参与保留策略、把好的挤掉，等真去恢复时才报错。
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp-part");
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}
pub fn save_to(path: &std::path::Path, cfg: &Config) -> bool {
    ensure_dirs();
    /* 备份密码先另存一份 —— 它**不碰 config.json**，却是"主文件解不开"时
     * 用户唯一能自救的那把钥匙。
     *
     * ⚠ 必须放在 `is_locked()` 之前：
     *   那道闸门保护的是 config.json（防止带着默认配置把它覆盖掉），
     *   不该连 `backup.key` 一起拦。否则启动提示里那句
     *   「在设置里重新填写备份密码后重启」永远无效 —— set_setting 存密码 →
     *   save() → 在这里直接 return，磁盘上什么都没变，重启后照样解不开，
     *   用户只会以为自己密码记错了。
     * ⚠ 锁写期间**只在非空时**写：那时手里是默认配置（backup_password 为空串），
     *   而 stash_backup_password("") 会**删掉**这把本来能用的钥匙。
     *   非锁写的正常路径保持老语义（清空密码 = 删掉存档）。 */
    let backup_pw = cfg.backup_password.trim().to_string();
    let locked = is_locked();
    if !locked || !backup_pw.is_empty() {
        stash_backup_password(&backup_pw);
    }
    /* ⚠⚠ v1.4.0：主文件解不开时**一律不写盘**（详见 `LOCKED` 的注释）。
     * 否则"带着默认配置跑一次"就会把那份完好但解不开的加密配置覆盖掉。 */
    if locked {
        crate::win::log("config: 主文件解不开（已锁写），本次不保存 —— 数据原样保留");
        return false;
    }
    /* ⚠ v3.0.5：这里以前是 `to_string_pretty` —— 给**加密输出**喂 pretty JSON
     * 是纯浪费，实测同一份配置 pretty 比紧凑多约 1.72× 字节。
     *
     * 为什么以前"看起来该 pretty"：早期版本主文件是明文，人会打开看；
     * v1.4.0 起主文件和备份**全部加密**（见下面那段），磁盘上根本没有人读的
     * 地方 —— 缩进和换行只是让 AES-GCM 的输入白白变大：
     *   · 每次保存都要多加密/多写 1.72× 的字节（横条尺寸这类小改动也会存一次）；
     *   · 每份滚动备份同样变大，而保留策略是"只留最近 10 份"，磁盘占用直接乘上去；
     *   · 云端上传的字节数也跟着涨。
     *
     * ⚠ 兼容性：读回来一律走 `serde_json::from_str::<Config>`（`load` /
     *   `load_backup_of` / `load_from`），JSON 解析对空白不敏感，
     *   所以**旧的 pretty 格式文件照样能读**，不需要迁移。下面的
     *   `旧pretty格式配置仍能读` 测试把这条钉住。
     *
     * ⚠ 另一处仍然保留 pretty：`export.rs` 的 `write_plain` —— 那是用户勾了
     *   「明文导出」时直接写给人看的文件，pretty 有意义，不能一起改。 */
    let Ok(s) = serde_json::to_string(cfg) else {
        return false;
    };
    /* ══════════════════════════════════════════════════════════════════
     * v1.4.0：**主文件和备份全部加密，磁盘上不留任何明文**
     *
     * 用户要求（原话）：「仔细核查一下，我们这个软件的所有的本地数据都要
     *   加密，就不能够以任何明文的方式来显示任何的用户数据」。
     *
     * r92 时只加密了备份，主文件 `config.json` 故意留明文（理由写在这儿：
     * "加密它就得在启动最早期要密码"）。v1.4.0 把这条口子堵上：
     *   · 有备份密码 → 用密码加密（可跨机，用户选的口径）；
     *   · 没有密码（首次运行）→ DPAPI 加密（跟 Windows 账户走）；
     *   · **加密失败就整体放弃写盘**，绝不退化成写明文。
     *
     * 启动时"要不要输密码"的问题用 `backup.key` 解决：密码本身用 DPAPI
     * 存一份（`stash_backup_password`），所以本机上无感解锁；换机时才需要
     * 用户重新填（见 `load_backup_password`）。
     * ══════════════════════════════════════════════════════════════════ */
    /* 备份密码在上面已经取出来并存档了（`backup_pw`）：写备份要用它加密、
     * 轮转时读旧备份也要用它解密。这里只做闭环确认，不重复 stash ——
     * 重复写一次没有意义，还会把"锁写期间不写 backup.key"那条规则绕过去。 */
    let seal = |plain: &str| -> Option<String> {
        match crate::crypto::seal(plain, &backup_pw) {
            Ok(t) => Some(t),
            Err(e) => {
                crate::win::log(&format!("config: 加密失败（{e}）—— 本次不写盘，绝不落明文"));
                None
            }
        }
    };
    let Some(main_text) = seal(&s) else {
        return false;
    };
    let backup_text = match seal(&s) {
        Some(t) => t,
        None => {
            // 加密失败不能写明文（那就把用户的"加密"承诺破了）
            crate::win::log("config: 滚动备份加密失败，本次不留备份（不写明文）");
            String::new()
        }
    };
    // 滚动备份落在**备份目录**（用户在设置里指定的目录；没指定就是数据目录），
    // 名字按用户要求来：`config(YYYY-MM-DD HH-MM-SS).QuickAchieve` ——
    // 「文件名(详细时间)」+ 软件名后缀（后缀用软件名也算一层防误认，
    // 资源管理器里不会一眼看成普通 json）。
    //
    // 每次成功保存之后，让备份与正式文件**保持一致**。早先只在「替换已有
    // 文件」时才留备份，于是「首次运行」这条路压根没有备份：用户装好、没改过
    // 设置、某次写文件写坏了 → 没有备份可退 → 配置直接归零。现在每次都写一份，
    // 代价是多一次几十 KB 的写入，换来的是任何时刻都有一份可用的完整副本。
    //
    // ⚠ 只保留**一份**：save_to 调用非常频繁（横条尺寸之类的小改动都会存一次），
    // 每次保存都新写一个带时间戳的文件，一天就能攒出几百个垃圾。
    //
    // ⚠ 但"先删旧的、再写新的"顺序是错的：主文件写失败时这里会 return，
    //   那时旧的滚动备份已经被删干净、新的还没写 —— 备份族一份不剩。
    //   正确顺序是**先写新备份、成功了再删旧的**（下面就是这么排的）。
    /* 滚动备份落点（v1.4.0 口径）：
     *
     *   · 用户设了备份目录 → 用他的；
     *   · 没设 + 写的是**正式主文件** → exe 旁边的 `Quick Achieve back`
     *     （用户要求"所有备份都放这个文件夹"）；
     *   · 没设 + 写的是**注入的路径**（测试传临时文件）→ 就放它旁边，
     *     绝不往真实目录里塞测试配置（2026-10-22 的事故，见 r99 记录）。 */
    let bdir = if !cfg.backup_dir.trim().is_empty() {
        backup_dir_of(cfg)
    } else if path == config_path() {
        default_backup_dir()
    } else {
        path.parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(default_backup_dir)
    };
    let bak = bdir.join(rolling_backup_name(&backup_stamp()));
    let tmp = path.with_extension("json.tmp");
    // ⚠ 换名失败（杀软实时扫描 / 网盘占用 / 权限）时**绝不能直接往目标文件写**。
    //
    // 以前这里有一句"换名失败就退回 std::fs::write(path)"——那恰恰把整段注释
    // 宣称要避免的事情又做了一遍：直接写到一半被杀/断电，就会留下半截 JSON，
    // 下次 load 解析失败，用户配置全丢（而且 .bak 是在这之后才写的，连退路都
    // 来不及留）。现在的做法是：换个小退避重试几次，仍然失败就整体放弃
    // ——宁可这次没存上，也不能冒"把唯一的好文件写坏"的风险。
    let mut write_ok = false;
    for attempt in 0..3 {
        // ⚠ 写的是 `main_text`（密文信封），**不是** `s`（明文）
        if std::fs::write(&tmp, main_text.as_bytes()).is_ok()
            && std::fs::rename(&tmp, path).is_ok()
        {
            write_ok = true;
            break;
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(30 * (attempt + 1)));
        }
    }
    if !write_ok {
        let _ = std::fs::remove_file(&tmp);
        note_save_error(&format!(
            "配置写不进去（{}）—— 换个磁盘 / Windows 位置？",
            path.display()
        ));
        return false;
    }
    /* 主文件已经落盘，再更新备份目录 sidecar。只在写**真实** config.json
     * 时做：测试/探针用临时路径，不该碰用户的真实数据目录。 */
    if path == config_path() && !crate::PROBE.load(std::sync::atomic::Ordering::SeqCst) {
        write_backup_dir_hint(&cfg.backup_dir);
    }
    /* 新备份也走"临时文件 + rename"（以前是裸 fs::write，写一半被杀就只剩
     * 半截文件，而它恰恰是主文件坏掉时唯一的退路）。写成功之后再清旧的。
     *
     * r92：写的是 `backup_text`（设了密码时是密文信封），不再是明文 `s`。
     * 加密失败时 `backup_text` 是空串 —— 那种情况**整个跳过备份写入**，
     * 绝不退化成写明文。 */
    if backup_text.is_empty() {
        return true; // 主文件已经写成功了，只是没留滚动备份
    }
    /* v2.23.25：探针模式**不写滚动备份、也不轮转**。
     * 备份目录来自配置（不是数据目录），探针跑一次就会在用户**真实**的备份目录里
     * 多一份快照、并按保留策略删掉最旧的一份 —— 诊断工具不该动用户数据。 */
    if crate::PROBE.load(std::sync::atomic::Ordering::SeqCst) {
        crate::win::log("config: 探针模式，跳过滚动备份与轮转");
        return true;
    }
    let bak_tmp = bak.with_extension("tmp");
    let bak_ok = std::fs::write(&bak_tmp, backup_text.as_bytes()).is_ok()
        && std::fs::rename(&bak_tmp, &bak).is_ok();
    if !bak_ok {
        let _ = std::fs::remove_file(&bak_tmp);
        crate::win::log(&format!(
            "config: 滚动备份写入失败（{}），保留旧的备份不删",
            bak.display()
        ));
        /* 主文件已经写成功了，所以这里**不用气泡打扰用户** ——
         * 只是少了一份滚动备份，属于降级而不是失败。 */
        return true;
    }
    /* v2.23.121：保留策略 = **只留最近 10 份**（用户口径：「只保留最近的 10 份。
     * 其他的就都删掉」）。
     *
     * 旧策略（v2.23.117）是"普通备份留 8 份 + 比本次更有价值的额外保护 +
     * 总数硬上限 40"。它有两个实际代价：
     *   · 每次保存都要把每份旧备份**解密**算完整度，份数一多保存就变慢；
     *   · "受保护"的备份永远不淘汰，目录会一直涨（用户机器上已攒到 203 份）。
     *
     * 现在只按时间淘汰：文件名里的时间戳是零填充的，字典序就是时间序；
     * 连同本次刚写下的这份，一共留 `MAX_BACKUPS` 份，其余直接删。不再解密、
     * 不再按内容打分，保存开销恒定。
     *
     * ⚠ 删除范围严格限定在备份族的文件名（滚动 / 立即 / 恢复前快照），
     *   用户自己放进备份目录的其它文件一概不碰。旧密码加过密、本进程读不
     *   出来的备份也会按时间淘汰 —— 这是用户明确要求的"其他的都删掉"。 */
    prune_backups(&bdir, MAX_BACKUPS);

    true
}

/// 把用户挑的图片复制进 icons 目录，返回落地后的文件名
pub fn stash_icon(engine: &str, src: &std::path::Path) -> Option<String> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let safe: String = engine
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let file = format!("{}.{}", safe, ext);
    ensure_dirs();
    std::fs::copy(src, icons_dir().join(&file)).ok()?;
    Some(file)
}

pub fn drop_icon(file: &str) {
    let _ = std::fs::remove_file(icons_dir().join(file));
}

pub fn mime_of(file: &str) -> &'static str {
    let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

pub(crate) const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 把 `data` 的 base64 直接追加进 `out`（只追加 ASCII 字节）。
///
/// 供「前缀 + base64」的调用方（data URL 等）一次分配直接拼好，省掉先产出一份
/// 完整 base64 字符串再复制进结果的那份临时内存。
pub fn push_base64(data: &[u8], out: &mut Vec<u8>) {
    // 3 字节 → 4 个 ASCII 字符直接按字节写进 Vec，省掉逐字符 `push(char)`
    // 的 UTF-8 编码与容量检查。OCR 一次识别会对同一张图做多轮 base64，
    // 这里是最常走的热路径之一。
    let (chunks, rem) = data.as_chunks::<3>();
    out.reserve(chunks.len() * 4 + if rem.is_empty() { 0 } else { 4 });
    for c in chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        out.extend_from_slice(&[
            B64[((n >> 18) & 63) as usize],
            B64[((n >> 12) & 63) as usize],
            B64[((n >> 6) & 63) as usize],
            B64[(n & 63) as usize],
        ]);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.extend_from_slice(&[
            B64[((n >> 18) & 63) as usize],
            B64[((n >> 12) & 63) as usize],
            b'=',
            b'=',
        ]);
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.extend_from_slice(&[
            B64[((n >> 18) & 63) as usize],
            B64[((n >> 12) & 63) as usize],
            B64[((n >> 6) & 63) as usize],
            b'=',
        ]);
    }
}

pub fn base64(data: &[u8]) -> String {
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
    push_base64(data, &mut out);
    // SAFETY：上面只写入 B64 里的大写/小写字母、数字、`+`、`/` 和 `=`，全是 ASCII。
    unsafe { String::from_utf8_unchecked(out) }
}

pub fn data_url(file: &str, bytes: &[u8]) -> String {
    let mime = mime_of(file);
    let mut out = Vec::with_capacity(22 + mime.len() + bytes.len().div_ceil(3) * 4);
    out.extend_from_slice(b"data:");
    out.extend_from_slice(mime.as_bytes());
    out.extend_from_slice(b";base64,");
    push_base64(bytes, &mut out);
    // SAFETY：前缀与 base64 输出全是 ASCII。
    unsafe { String::from_utf8_unchecked(out) }
}

pub fn base64_decode(s: &str) -> Vec<u8> {
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    out
}

/// 把导出文件里的 data URL 还原成 icons 目录下的图标文件，返回文件名。
pub fn restore_icon(engine: &str, data_url: &str) -> Option<String> {
    let comma = data_url.find(',')?;
    let head = &data_url[..comma];
    let body = data_url[comma + 1..].trim();
    let ext = if head.contains("svg") {
        "svg"
    } else if head.contains("jpeg") || head.contains("jpg") {
        "jpg"
    } else if head.contains("gif") {
        "gif"
    } else if head.contains("webp") {
        "webp"
    } else if head.contains("bmp") {
        "bmp"
    } else if head.contains("icon") {
        "ico"
    } else {
        "png"
    };
    let bytes = base64_decode(body);
    if bytes.is_empty() {
        return None;
    }
    let safe: String = engine
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let file = format!("{}.{}", safe, ext);
    ensure_dirs();
    std::fs::write(icons_dir().join(&file), bytes).ok()?;
    Some(file)
}

/// icons 目录里「文件名 = 引擎名」的默认图标（#138）。
///
/// 用户原话：「读取 C:\Users\64381\AppData\Roaming\QuickAchieve\icons 目录中的
/// 自定义图标，并将其设为软件中相应引擎的默认图标」。
///
/// 约定与 [`stash_icon`] 的落地规则一致（用户在图库挑的图就存成
/// `<引擎名>.<ext>`），所以这个目录里躺着的文件**大概率本身就是 override
/// 文件**。调用方（main.rs 的 config_view）会先把 overrides 已引用的文件
/// 剔掉，剩下的才是「用户手动丢进来、想当某个引擎默认图标」的。
///
/// 返回 `(文件名去掉扩展名, 文件路径)`，按路径排序保证结果稳定。
/// 只收图片扩展名，别的文件（.json、.db 之类）不碰。
pub fn dir_icon_defaults() -> Vec<(String, std::path::PathBuf)> {
    let dir = icons_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
    for ent in rd.flatten() {
        let path = ent.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg"
        ) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.is_empty() {
            continue;
        }
        out.push((stem.to_string(), path));
    }
    out.sort();
    out
}

/// 动 APPDATA 的测试拿这把锁串行 —— set_var 是进程级的，并行跑会互相踩。
///
/// 放在模块级（而不是 mod tests 里）是为了让 main.rs 的测试也能拿：
/// 备份往返测试要写真的图标文件进 icons 目录，而 icons_dir() 是从 APPDATA
/// 派生的 —— 不拿这把锁的话，隔壁测试把 APPDATA 指到临时目录、用完
/// remove_dir_all 一删，这边写文件就「系统找不到指定的路径」。
#[cfg(test)]
pub static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// r96：**跨模块**的测试大锁。
///
/// # 为什么 ENV_LOCK 不够
///
/// `ENV_LOCK` 只保护"**正在改** APPDATA"的那一小段。而 `load_from` /
/// `save_to` / `data_dir()` 是在**读**它 —— 改和读不在同一时刻发生，
/// 并发下 A 测试已改完、B 测试正在读，照样串味。
///
/// 实测（150 遍里第 1 遍就复现）：
///   `auto_backup_gate_skips_when_only_volatile_keys_changed`
///   panicked at main.rs:15633 —— 它断言"改了 bar_list 就该判成有改动"，
///   而 `changed_since_last_backup` 读到的 config_view 是隔壁 config 测试
///   摆进去的那份（bar_list 恰好也含 Google），实质指纹撞车。
///
/// 于是 config.rs 自己那一摞测试 + main.rs 里用 `AppDataTemp` 的测试，
/// **全部共用这一把**。
///
/// # 用法
///
/// ```ignore
/// let _serial = config::test_lock();
/// ```
///
/// ⚠ 守卫要活到测试结束：绑到 `_serial` 这种下划线变量上，
/// 别写 `let _ = ...`（那会当场 drop、锁立刻释放，还一句警告都没有）。
#[cfg(test)]
static CFG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 拿 [`CFG_TEST_LOCK`]；锁被 poison 了也照拿（一条测试炸了不该连累其余）。
#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    CFG_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /* ── v3.0.5：写盘改用紧凑 JSON（`to_string_pretty` → `to_string`）──────
     *
     * 改的理由是加密输出不需要缩进（实测 pretty 比紧凑多约 1.72× 字节）。
     * 但这条改动**碰的是持久化格式**，所以必须钉住两件事：
     *   ① 老用户磁盘上已有的 pretty 格式文件照样能读回来（不写迁移）；
     *   ② 紧凑与 pretty 两种文本解析出来的 `Config` **完全等价**
     *      —— 否则"改格式"就变成了"悄悄改了语义"。 */

    /// 老用户磁盘上的 pretty 格式配置必须能正常读回来。
    ///
    /// 这条是上面那个改动唯一的真实风险点：万一读端哪里依赖了缩进
    /// （比如按行处理、或某个 `#[serde]` 特性对空白敏感），升级用户会当场丢配置。
    /// 读端全部走 `serde_json::from_str::<Config>`，JSON 解析对空白不敏感，
    /// 这里把结论钉成测试。
    #[test]
    fn 旧pretty格式配置仍能读() {
        let pretty = r#"{
  "delay_ms": 250,
  "bar_list": [
    "百度",
    "Google"
  ],
  "last_engine": "百度",
  "grid_show_label": false
}"#;
        let cfg: Config = serde_json::from_str(pretty).expect("旧 pretty 格式配置必须能读");
        assert_eq!(cfg.delay_ms, 250, "数值字段不能因为缩进而读丢");
        assert_eq!(
            cfg.bar_list,
            vec!["百度".to_string(), "Google".to_string()],
            "数组元素与顺序不能因为换行而变"
        );
        assert_eq!(cfg.last_engine.as_deref(), Some("百度"));
        assert!(!cfg.grid_show_label, "显式 false 要读成 false，不能被默认值 true 吃掉");
    }

    /// 紧凑与 pretty 两种文本必须解析出**同一份**配置。
    ///
    /// 写法上刻意**不**比字符串（那只会测"序列化器输出长什么样"），
    /// 而是各自解析成 `Config` 再整体比 —— 真正要防的是"语义漂移"：
    /// 比如哪天有人给某个字段加了 `#[serde(flatten)]`，两种格式的解析结果
    /// 就可能不一致，而那时磁盘上两种格式的文件**同时存在**（老备份 + 新主文件）。
    #[test]
    fn 紧凑与pretty解析结果等价() {
        let mut cfg = Config::default();
        cfg.delay_ms = 250;
        cfg.bar_list = vec!["百度".into(), "Google".into()];
        cfg.last_engine = Some("百度".into());
        cfg.grid_show_label = false;

        let compact = serde_json::to_string(&cfg).expect("紧凑序列化");
        let pretty = serde_json::to_string_pretty(&cfg).expect("pretty 序列化");

        // 顺手把"确实变小了"也钉住 —— 改动的目的就是它，回归成 pretty 的话这里会红。
        assert!(
            compact.len() < pretty.len(),
            "紧凑格式必须比 pretty 短（compact={} pretty={}）",
            compact.len(),
            pretty.len()
        );

        let from_compact: Config = serde_json::from_str(&compact).expect("紧凑格式要能读");
        let from_pretty: Config = serde_json::from_str(&pretty).expect("pretty 格式要能读");

        // Config 没有 PartialEq，退化成"各自再序列化成紧凑串后逐字节比"。
        let a = serde_json::to_string(&from_compact).expect("回写紧凑");
        let b = serde_json::to_string(&from_pretty).expect("回写紧凑");
        assert_eq!(a, b, "两种格式读出来的配置必须完全等价");
    }

    /* ── v3.0.1：`--clean-webview` 的删除边界 ─────────────────────────
     *
     * `--clean-webview <dir>` 会递归删目录，所以判据必须"只认真实存在的、
     * 父目录为 %TEMP% 且名字带前缀的目录"。下面几条覆盖四类输入。 */

    /// 自己按前缀建的真目录 → 真
    #[test]
    fn is_webview_tmp_dir_accepts_own_dir() {
        let p = std::env::temp_dir().join(format!("{WEBVIEW_TMP_PREFIX}test-accept"));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建测试目录");
        assert!(is_webview_tmp_dir(&p), "%TEMP% 下的前缀目录应当被认作可删");
        let _ = std::fs::remove_dir_all(&p);
    }

    /// `C:\Windows` 这种系统目录 → 假（父目录不是 %TEMP%）
    #[test]
    fn is_webview_tmp_dir_rejects_system_dir() {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let p = std::path::PathBuf::from(windir);
        assert!(!is_webview_tmp_dir(&p), "系统目录绝不能判真");
    }

    /// `%TEMP%` 下但不带前缀的目录 → 假（别的程序的临时文件不能碰）
    #[test]
    fn is_webview_tmp_dir_rejects_other_temp_dir() {
        let p = std::env::temp_dir().join("QuickAchieve-not-ours");
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建测试目录");
        assert!(!is_webview_tmp_dir(&p), "没有前缀的目录不能删");
        let _ = std::fs::remove_dir_all(&p);
    }

    /// 用 `..` 从前缀目录"逃"到 %TEMP% 的父目录 → 假（canonicalize 后父目录变了）
    #[test]
    fn is_webview_tmp_dir_rejects_dotdot_escape() {
        let own = std::env::temp_dir().join(format!("{WEBVIEW_TMP_PREFIX}test-escape"));
        std::fs::create_dir_all(&own).expect("建测试目录");
        // `%TEMP%\QuickAchieve-WebView2-test-escape\..` → 规范化后就是 %TEMP% 本身
        let escape = own.join("..");
        assert!(
            !is_webview_tmp_dir(&escape),
            "`..` 穿越退到 %TEMP% 之后不应再被判真"
        );
        // 更狠一层：退到 %TEMP% 的父目录（名字里通常没前缀，父目录也不是 %TEMP%）
        let escape2 = own.join("..").join("..");
        assert!(!is_webview_tmp_dir(&escape2), "再退一层也不能判真");
        let _ = std::fs::remove_dir_all(&own);
    }

    /* ── v3.0.1：全新配置的默认 OCR 引擎 ───────────────────────────────
     *
     * 钉住"默认走本地"这件事：新装用户没有在线 Key，默认给一家要密钥的引擎
     * 就是"第一次点 OCR 必然失败"，而且配了之后会按量计费。 */

    #[test]
    fn default_ocr_engine_is_local_windows() {
        let c = Config::default();
        assert_eq!(
            c.ocr_engine, "windows",
            "全新配置必须默认走本地离线引擎（在线引擎要 Key、按量计费）"
        );
        assert!(
            crate::ocr_engines::find(&c.ocr_engine).is_some(),
            "默认引擎必须在注册表里，否则界面上一格都对不上"
        );
        // sanitize 不许把它换掉（它能换的前提是 id 在注册表里找不到）
        assert_eq!(
            sanitize(Config::default()).ocr_engine,
            "windows",
            "sanitize 不该动一个合法的默认引擎"
        );
    }

    /* ── v2.23.129：内置软件引擎（欧路词典） ───────────────────────── */

    #[test]
    fn builtin_apps_has_eudic_with_query_slot() {
        let apps = builtin_apps();
        let eudic = apps
            .iter()
            .find(|a| a.id == EUDIC_APP_ID)
            .expect("内置清单里应该有欧路词典");
        assert_eq!(eudic.name, "欧路词典");
        assert_eq!(eudic.kind, "search");
        // 搜索类必须能塞进搜索词，否则点一下只会打开软件、不查词
        assert!(has_query_slot(&eudic.args), "内置参数里必须带搜索词占位符");
        assert!(!eudic.url.trim().is_empty(), "内置路径不能是空串");
        assert!(!eudic.admin, "查词是高频动作，默认不提权");
    }

    #[test]
    fn seed_builtin_apps_only_once() {
        let mut cfg = Config::default();
        cfg.apps.clear();
        cfg.bar_list.clear();
        assert!(seed_builtin_apps(&mut cfg), "第一次应该写进配置");
        assert_eq!(cfg.apps.len(), 1);
        let key = app_icon_key(EUDIC_APP_ID);
        assert_eq!(key, "@app:eudic", "哨兵必须是 @app:<id> 这一套");
        assert!(
            cfg.bar_list.iter().any(|k| k == &key),
            "第一次写进来时哨兵要一起进横条"
        );
        // 第二次不许再动：用户把它删掉是他的决定
        assert!(!seed_builtin_apps(&mut cfg));
        assert_eq!(cfg.apps.len(), 1);

        // 换个新配置也还是只有一条（不会因为"标记位"被重置而重复堆）
        cfg.apps_builtin_seeded = false;
        assert!(seed_builtin_apps(&mut cfg));
        assert_eq!(cfg.apps.len(), 1, "同名的不许重复加");
    }

    #[test]
    fn seed_builtin_apps_keeps_user_row() {
        let mut cfg = Config::default();
        cfg.apps.clear();
        cfg.bar_list.clear();
        // 保存时会校验路径真的在盘上 —— 拿测试二进制自己当那个 exe
        let me = std::env::current_exe()
            .expect("拿不到测试自己的路径")
            .display()
            .to_string();
        let mut mine = clean_app_full(
            &cfg,
            "欧路词典",
            &me,
            "search",
            "-w {query}",
            false,
            None,
        )
        .expect("手工加一个同名软件本身是合法的");
        mine.id = "mine".into();
        cfg.apps.push(mine);
        assert!(seed_builtin_apps(&mut cfg));
        assert_eq!(cfg.apps.len(), 1, "用户自己加过同名的，就不再塞内置那条");
    }

    #[test]
    fn seed_builtin_apps_dedupes_by_same_exe() {
        // 用户在我内置之前就自己加过欧路词典（名字可能写的是「欧路」）——
        // 名字对不上时靠 exe 路径判重，不能给他并排两条一样的格子。
        let Some(exe) = find_eudic_exe() else {
            return; // 这台机器没装：后面的分支没法构造，直接跳过
        };
        let mut cfg = Config::default();
        cfg.apps.clear();
        cfg.bar_list.clear();
        let mut mine = clean_app_full(&cfg, "欧路", &exe, "search", "-w {query}", false, None)
            .expect("手工加一个不同名、同 exe 的软件是合法的");
        mine.id = "mine".into();
        cfg.apps.push(mine);
        assert!(seed_builtin_apps(&mut cfg));
        assert_eq!(cfg.apps.len(), 1, "指向同一个 exe 的不许重复加");
        assert!(cfg.apps_builtin_seeded, "标记位还是要立起来");
    }
    #[test]
    fn find_eudic_exe_result_is_real_file() {
        // 这台机器装没装不一定 —— 只在"探到了"的时候校验：绝不能返回一个不存在的路径
        if let Some(p) = find_eudic_exe() {
            assert!(
                std::path::Path::new(&p).is_file(),
                "探测到的路径必须真的存在：{p}"
            );
            assert!(p.to_lowercase().ends_with("eudic.exe"));
        }
    }

    /* ══════════════════════════════════════════════════════════════════
     * r96：**所有**碰 config 文件的测试共用一把进程级互斥锁
     *
     * # 为什么要全员串行
     *
     * 之前只有个别测试拿 `ENV_LOCK`（改 APPDATA 的那两条），其余并行跑。
     * 而 `load_from` / `save_to` 都**间接依赖**进程级环境：
     *   · `load_backup_of` 最后会退到 `backup_dir_of(&Config::default())`
     *     → `data_dir()` → **读 `%APPDATA%`**；
     *   · `save_to` 的滚动备份落点同样是它。
     *
     * 于是并发下会出现这样的交叉：A 测试把 APPDATA 换成自己的 TempDir，
     * B 测试正在"写坏主文件→期望从**自己的**目录回退"，却读到 A 目录里
     * 的备份。实测症状（100 遍里第 15 遍）：
     *   `config_survives_restart_and_corruption` 断言 `delay_ms == 4321`，
     *   实际拿到 **2** —— 那是隔壁测试 `save_never_leaves_a_half_written_config`
     *   循环里的第 3 次保存值。
     *
     * # 为什么不用"每条测试自己改 APPDATA"
     *
     * 那是把进程级状态当局部变量用：cargo test 默认多线程并行，
     * set_var 的**窗口期**没法消除（哪怕各自 restore，中间那一瞬就是竞态）。
     * 真正隔离只能靠进程级的串行。
     *
     * # 代价
     *
     * 这些测试全部串行：config 模块 100+ 条子里大头是纯内存计算，
     * 真碰盘的是少数几条，串行后总时长从 ~0.6s 涨到 ~1.5s —— 可接受。
     *
     * ⚠️ 实体（`CFG_TEST_LOCK`）放在**模块级**而不是这里，另配 `pub fn
     *   test_lock()`：main.rs 那摞用 `AppDataTemp` 的测试同样在改 / 读
     *   `%APPDATA%`，必须拿**同一把**。只在各自模块内互斥的话，跨模块
     *   照样互相踩（实测见 `test_lock` 的注释）。
     * ══════════════════════════════════════════════════════════════════ */

    /// 拿进程级大锁。锁被 poison 了也照拿（一条测试炸了不该连累其余）。
    ///
    /// 实体在模块级（`CFG_TEST_LOCK`，另有 `pub fn test_lock()`）——
    /// 因为 main.rs 的测试（用 `AppDataTemp` 改 `%APPDATA%`）也要拿**同一把**。
    ///
    /// `pub(super)`：隔壁 `mod sanitize_tests` 复用同一把（两把锁挡不住
    /// 同一份进程级状态）。
    pub(super) fn big_lock() -> std::sync::MutexGuard<'static, ()> {
        test_lock()
    }

    /// `big_lock` 的**哨兵变量名**（只为说明调用点该用什么名字）。
    ///
    /// 统一 `let _serial = big_lock();` 而不是 `let _g = ...`：
    /// 那几条用 `tmp_file()` 的测试已经有一个 `let (f, _g) = tmp_file(...)`
    /// （`_g` 是临时候目录的保活句柄）。两处都叫 `_g` 会撞名 ——
    /// 锁的句柄当场被覆盖、**锁就释放了**，等于没加隔离，
    /// 而编译器一句警告都没有（`_` 前缀允许重定义）。
    /// 调 `set_setting` 的 main.rs 测试那边统一用 `_serial`，这里保持同一个名字。
    #[expect(dead_code)]
    const SERIAL_GUARD: () = ();

    /// 一个临时目录，测试结束自动删。
    ///
    /// 刻意**不用**改 `APPDATA` 的全局环境变量来隔离 —— 那是进程级的，
    /// 并行跑测试时会互相踩（A 的测试跑到一半 B 改了 APPDATA）。
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "qs-cfg-{}-{}",
                tag,
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn file(&self) -> std::path::PathBuf {
            self.0.join("config.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// v2.23.118：便携安装 → `%APPDATA%` 的迁移。
    ///
    /// 这条路的破坏性在于"最后会删旧目录"，所以必须钉住三件事：
    ///   ① 内容真的复制过去了（配置 / 图标 / 备份）；
    ///   ② 校验通过之后旧目录才消失；
    ///   ③ 有一项对不上就报错、且**旧数据原样保留**。
    #[test]
    fn portable_install_migrates_and_cleans_after_verify() {
        let _serial = big_lock();
        let t = TempDir::new("migrate");
        let src = t.0.join("Quick Achieve data");
        let back = t.0.join("Quick Achieve back");
        let dst = t.0.join("appdata").join("QuickAchieve");
        std::fs::create_dir_all(src.join("icons")).unwrap();
        std::fs::create_dir_all(&back).unwrap();
        std::fs::write(src.join("config.json"), b"{\"x\":1}").unwrap();
        std::fs::write(src.join("icons").join("a.png"), b"1234567890").unwrap();
        std::fs::write(src.join("elevate.pref"), b"1").unwrap();
        std::fs::write(back.join("config.auto(1).QuickAchieve"), b"bak").unwrap();

        let msg = migrate_portable_install(&src, &back, &dst).expect("迁移应该成功");
        assert!(msg.contains("已迁移到单 EXE 模式"), "{msg}");
        assert_eq!(std::fs::read(dst.join("config.json")).unwrap(), b"{\"x\":1}");
        assert_eq!(
            std::fs::read(dst.join("icons").join("a.png")).unwrap(),
            b"1234567890"
        );
        assert!(dst.join("back").join("config.auto(1).QuickAchieve").is_file());
        assert!(!src.exists(), "校验通过后旧数据目录应被删掉");
        assert!(!back.exists(), "校验通过后旧备份目录应被删掉");
    }

    /// 迁移的"校验不过就不删"：目标目录被一个同名**目录**占住（
    /// config.json 传不过去）→ 必须报错，且源目录一个字节都不能动。
    #[test]
    fn portable_migration_failure_keeps_source() {
        let _serial = big_lock();
        let t = TempDir::new("migratefail");
        let src = t.0.join("Quick Achieve data");
        let back = t.0.join("Quick Achieve back");
        let dst = t.0.join("appdata");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("config.json"), b"{\"keep\":true}").unwrap();
        // 目标目录里先放一个**名为 config.json 的目录**：fs::copy 会失败
        std::fs::create_dir_all(dst.join("config.json")).unwrap();

        let err = migrate_portable_install(&src, &back, &dst).expect_err("应该失败");
        assert!(err.contains("config.json"), "{err}");
        assert!(src.join("config.json").is_file(), "失败时源数据必须原样保留");
    }

    /// v2.23.80：全新安装也要播种网格页。
    ///
    /// 不加这一条时，新装的第一次启动 `load_from` 直接返回 `Config::default()`
    /// （不过 sanitize），`grid_pages` 是空数组 —— 用户按 Ctrl+Shift+G 打开网格、
    /// 点空格子添加内容，`set_grid_items` 找不到可写的页，命令静默成功但什么都没存，
    /// 格子还是空的。第二次启动被 sanitize 播种后才恢复正常。
    #[test]
    fn fresh_config_gets_a_seeded_grid_page() {
        let _serial = big_lock();
        let t = TempDir::new("freshgrid");
        let c = load_from(&t.file());
        assert!(!c.grid_pages.is_empty(), "全新配置也要有第一页");
        assert!(!c.grid_list.is_empty(), "第一页应从默认横条播种");
        assert!(c.grid_seeded, "播种标记要落上，避免下次再播一遍");
    }

    /// 把 `data_dir()` 临时指到某个目录（v1.4.0 起走 `QS_DATA_DIR`）。
    ///
    /// 为什么不再用 `APPDATA`：便携模式的数据目录在 exe 旁边，`data_dir()`
    /// 只有在 `QS_DATA_DIR` 没设、且**不是测试二进制**时才会去探便携目录。
    /// 测试想模拟"真实数据目录"，唯一正确的方式就是设 `QS_DATA_DIR`。
    struct DataDirEnv {
        old: Option<String>,
    }

    impl DataDirEnv {
        fn new(dir: &std::path::Path) -> Self {
            let old = std::env::var("QS_DATA_DIR").ok();
            std::env::set_var("QS_DATA_DIR", dir);
            Self { old }
        }
    }

    impl Drop for DataDirEnv {
        fn drop(&mut self) {
            match &self.old {
                Some(v) => std::env::set_var("QS_DATA_DIR", v),
                None => std::env::remove_var("QS_DATA_DIR"),
            }
        }
    }

    // ENV_LOCK 声明在模块级（文件上方），main.rs 的测试拿的是同一把 ——
    // 那边也要写 icons 目录，必须和这里改 APPDATA 的测试串行。

    /* ══════════════════════════════════════════════════════════════════
     * r99：`load_from` 归一之后**只能写回自己那个 path**
     *
     * 2026-10-22 的真实事故：`cargo test` 跑完，用户真实的 `config.json`
     * 变成了一份 `delay_ms = 4321` 的测试配置（自定义引擎/收藏/图标/
     * OCR+WebDAV 密钥全没了，连 `backup.key` 都被删了）。
     *
     * 链条就是这一行：`load_from(临时文件)` → sanitize 改了东西 →
     * `save()`（写**全局** config_path()）→ 真实配置被测试数据覆盖。
     * 这条测试把它钉死。
     * ══════════════════════════════════════════════════════════════════ */
    /* ── v1.5.9：凭据计数 ──────────────────────────────────────────────
     *
     * 这个数字会出现在「备份」页（"当前配置里有 N 项凭据会跟着备份走"）。
     * 数错了不会崩，但会让人怀疑自己的 Key 没被备份 —— 所以口径要钉住：
     * **只数填了值的**，空白不算；百度那套老字段与 map 不重复计。 */
    #[test]
    fn 凭据只数填了值的项() {
        let mut c = Config::default();
        assert_eq!(secret_count(&c), 0, "默认配置一项都没有");

        c.github_token = "ghp_x".into();
        assert_eq!(secret_count(&c), 1, "令牌算一项");

        c.ocr_key = "AKID".into();
        c.webdav_pass = "app-pw".into();
        assert_eq!(secret_count(&c), 3);

        // 纯空白不算填了 —— sanitize 之后仍可能是空白，别把它数进去
        c.github_token = "   ".into();
        assert_eq!(secret_count(&c), 2);

        // 多引擎那两组按**条目**数，空条目跳过
        c.ocr_keys.insert("baidu".into(), "k1".into());
        c.ocr_keys.insert("ali".into(), "  ".into());
        c.ocr_secrets.insert("baidu".into(), "s1".into());
        // 此时：webdav_pass(1) + k1(1) + s1(1) = 3
        // ocr_key 是百度老字段，map 里已有 baidu → 不重复计
        assert_eq!(secret_count(&c), 3, "webdav_pass + baidu 的 k1/s1，老字段不重复计");
    }

    /// 百度老字段与 map 不能各算一次（同一份 Key 的两种存法）。
    #[test]
    fn 百度老字段与map不重复计() {
        let mut c = Config::default();
        c.ocr_key = "old-key".into();
        c.ocr_secret = "old-secret".into();
        assert_eq!(secret_count(&c), 2, "只有老字段时按两项算");

        // 迁移到 map 之后，老字段还在（读取会回退），但只能算一次
        c.ocr_keys.insert("baidu".into(), "old-key".into());
        c.ocr_secrets.insert("baidu".into(), "old-secret".into());
        assert_eq!(secret_count(&c), 2, "map 里有 baidu 时老字段不再计");
    }

    #[test]
    fn load_from_never_writes_the_global_config_path() {
        let _serial = big_lock();
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        // 假装"真实数据目录"就是这个空目录
        let fake = TempDir::new("global");
        let _dir_env = DataDirEnv::new(&fake.0);

        // 摆一份"启动归一会改动"的配置：`CHN` 是百度不认的旧枚举，会归一成 CHN_ENG
        let t = TempDir::new("inject");
        let mut c = Config::default();
        c.ocr_lang = "CHN".to_string();
        save_to(&t.file(), &c);
        let back = load_from(&t.file());
        assert_eq!(back.ocr_lang, "CHN_ENG", "归一应当生效");
        assert!(
            !config_path().exists(),
            "load_from 把测试配置写进了真实数据目录：{}",
            config_path().display()
        );
    }

    /* ══════════════════════════════════════════════════════════════════
     * v1.4.0：磁盘上**不许有明文用户数据**
     *
     * 用户要求（原话）：「仔细核查一下，我们这个软件的所有的本地数据都要加密，
     *   就不能够以任何明文的方式来显示任何的用户数据」。
     *
     * 这三条测试就是那句话的可执行版本：主文件、备份、backup.key 三处
     * 落盘之后，文件内容里都不能出现任何一条用户数据。
     * ══════════════════════════════════════════════════════════════════ */

    /// 有备份密码时：主文件是密码信封，磁盘上看不到 OCR key / 密码 / 字段名。
    #[test]
    fn config_on_disk_is_encrypted_with_password() {
        let _serial = big_lock();
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let t = TempDir::new("enc1");
        let _dir_env = DataDirEnv::new(&t.0);

        let mut c = Config::default();
        c.backup_password = "pw-秘密-123".into();
        c.ocr_key = "AKID-秘密-密钥".into();
        save_to(&t.file(), &c);

        let raw = std::fs::read_to_string(t.file()).unwrap();
        assert_eq!(
            crate::crypto::envelope_version(&raw),
            Some(1),
            "有密码时主文件必须是密码信封"
        );
        for secret in ["AKID-秘密-密钥", "pw-秘密-123", "ocr_key", "backup_password"] {
            assert!(!raw.contains(secret), "磁盘上出现了明文：{secret}");
        }
        // 而且必须能原样读回来
        let back = load_from(&t.file());
        assert_eq!(back.ocr_key, "AKID-秘密-密钥");
        assert_eq!(back.backup_password, "pw-秘密-123");
    }

    /// 没有备份密码时：退回 DPAPI 信封，**依然**看不到明文。
    #[test]
    fn config_on_disk_is_encrypted_without_password() {
        let _serial = big_lock();
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let t = TempDir::new("enc2");
        let _dir_env = DataDirEnv::new(&t.0);

        let mut c = Config::default();
        c.webdav_user = "我的坚果云账号".into();
        c.ocr_key = "AKID-无密码也要密".into();
        save_to(&t.file(), &c);

        let raw = std::fs::read_to_string(t.file()).unwrap();
        assert_eq!(
            crate::crypto::envelope_version(&raw),
            Some(2),
            "没密码时应当退回 DPAPI 信封"
        );
        for secret in ["AKID-无密码也要密", "我的坚果云账号", "webdav_user"] {
            assert!(!raw.contains(secret), "磁盘上出现了明文：{secret}");
        }
        let back = load_from(&t.file());
        assert_eq!(back.ocr_key, "AKID-无密码也要密");
        assert_eq!(back.webdav_user, "我的坚果云账号");
    }

    /// `backup.key` 里也不能有明文密码（以前它是纯文本一行）。
    #[test]
    fn backup_key_is_not_plaintext() {
        let _serial = big_lock();
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let t = TempDir::new("bkey");
        let _dir_env = DataDirEnv::new(&t.0);

        stash_backup_password("我的密码-abc123");
        let raw = std::fs::read_to_string(backup_key_path()).unwrap();
        assert!(!raw.contains("我的密码-abc123"), "backup.key 里出现了明文密码");
        assert!(crate::crypto::looks_dpapi(&raw), "backup.key 应当是 DPAPI 信封");
        assert_eq!(load_backup_password(), "我的密码-abc123");

        // 清空密码 = 删掉存档（不能留个空文件让人误会）
        stash_backup_password("");
        assert!(!backup_key_path().exists());
    }

    /// 迁移时"哪些文件算配置族"的判据（搬走并重新封装的那些）。
    #[test]
    fn migration_classifies_config_files() {
        for n in [
            "config.json",
            "config(2026-10-22 10-00-00).QuickAchieve",
            "config.auto(2026-10-22 10-00-00).QuickAchieve",
            "config.before-webdav(2026-10-22 10-00-00).QuickAchieve",
            "config.broken(2026-10-22 10-00-00).QuickAchieve",
            "config.wiped(2026-10-21 07-29-56).QuickAchieve",
            "config.json.bad-1",
        ] {
            assert!(is_config_family(n), "{n} 应当算配置族");
        }
        for n in ["log.txt", "log.on", "last-backup.txt", "icons", "backup.key"] {
            assert!(!is_config_family(n), "{n} 不该算配置族");
        }
    }

    /// 便携目录的名字必须和用户说的一字不差（这是他自己要去文件夹里找的）。
    #[test]
    fn portable_dir_names_match_the_request() {
        assert_eq!(DATA_DIR_NAME, "Quick Achieve data");
        assert_eq!(BACKUP_DIR_NAME, "Quick Achieve back");
        assert!(portable_data_dir().ends_with(DATA_DIR_NAME));
        assert!(portable_backup_dir().ends_with(BACKUP_DIR_NAME));
        assert_eq!(
            portable_data_dir().parent(),
            portable_backup_dir().parent(),
            "数据目录和备份目录必须都在 exe 旁边"
        );
    }

    /* ══════════════════════════════════════════════════════════════════
     * r94：锁住"恢复最新 + 只在疑似被清空时才回退"这条口径
     *
     * 用户的硬要求（原话）：「备份肯定是要恢复最新的呀，这个逻辑就不能变，
     *   但要多一个检测环节，如果确实是手动操作，从而使得备份内容减少，
     *   那这应该就是正常的，而不是说一刀切看什么最多恢复什么。」
     *
     * 所以最容易改坏的两件事必须由测试钉住：
     *   ① 一份**纯默认**配置 → 判为"被清空"（异常，要救）；
     *   ② 一份**用户手动删减过**的配置 → 绝不能判成"被清空"（正常，照用）。
     * ══════════════════════════════════════════════════════════════════ */

    #[test]
    fn default_config_looks_wiped() {
        // 全新安装 = 全是默认值 = 零痕迹 → 必须判成"被清空"。
        // 这就是事故现场那一份（默认配置把用户数据盖掉后又存进了备份）。
        assert!(
            looks_wiped(&Config::default()),
            "纯默认配置必须被判定为「疑似被清空」"
        );
    }

    #[test]
    fn manual_trimming_is_not_wipe() {
        // 场景一：只留一个引擎，但留着它的自定义图标 —— 这是人手改的。
        let mut c = Config::default();
        c.overrides
            .insert("百度".into(), "baidu-1.png".into());
        assert!(!looks_wiped(&c), "有图标覆盖痕迹 → 不是被清空");

        // 场景二：只改过横条排列（不动引擎库 / 收藏 / 密钥）—— 也是人手改的。
        let mut c = Config::default();
        c.bar_list = vec!["必应".to_string(), "知乎".to_string()];
        assert!(!looks_wiped(&c), "横条被改过 → 不是被清空");

        // 场景三：清空了收藏，但还留着用过的引擎记录。
        let mut c = Config::default();
        c.recent_engines = vec!["Google".to_string()];
        assert!(!looks_wiped(&c), "有最近使用记录 → 不是被清空");
    }

    fn marked() -> Config {
        marked_in("")
    }

    /// 备份目录指到 dir 的 marked 配置（dir 空 = 数据目录）。
    ///
    /// 测试用它把滚动备份关进 TempDir，**不碰真实 %APPDATA%**：否则
    /// 「截断恢复」恢复出的可能是隔壁测试（甚至真机配置）写在数据目录里
    /// 的那份备份，断言对不上还查不出原因。
    fn marked_in(dir: &str) -> Config {
        let mut c = Config::default();
        c.backup_dir = dir.to_string();
        c.delay_ms = 4321;
        c.icon_size = 41;
        c.theme = "dark".into();
        c.bar_list = vec!["百度".into(), "Google".into()];
        // ⚠ 用**根地址**：sanitize 读回时会把"根地址 + 软件子目录"还原成根地址，
        //   marked() 里若存带子目录的形态，round-trip 对比就会差一截。
        c.webdav_url = "https://dav.jianguoyun.com/dav/".into();
        c
    }

    /// **这是「重启后配置还在」这条需求的直接验证。**
    ///
    /// 旧实现是 `unwrap_or_default()`：文件只要解析不了就静默换成默认配置。
    /// 表现就是用户重启电脑后看到设置全没了、横条回到出厂，而且**没有任何提示**。
    /// 这里逐个破坏文件，确认配置都还在。
    #[test]
    fn config_survives_restart_and_corruption() {
        let _serial = big_lock();
        let t = TempDir::new("restart");
        let f = t.file();
        // 备份关进 TempDir：滚动备份 config(...).QuickAchieve 就落在 f 旁边，
        // 恢复路径走「同目录滚动备份」这条，跟真机行为一致且完全隔离。
        let mc = marked_in(&t.0.to_string_lossy());

        // 第一次运行：存一份有辨识度的配置
        save_to(&f, &mc);
        assert!(f.exists(), "save_to 没把文件写出来");

        // 重启 1：正常读回
        let c1 = load_from(&f);
        assert_eq!(c1.delay_ms, 4321);
        assert_eq!(c1.icon_size, 41);
        assert_eq!(c1.theme, "dark");
        assert_eq!(c1.bar_list, vec!["百度", "Google"]);

        // 重启 2：文件被**截断**（写到一半被杀 / 断电，最常见的损坏形态）
        save_to(&f, &mc); // 先确保滚动备份有一份好的
        std::fs::write(&f, r#"{"delay_ms": 43"#).unwrap();
        let c2 = load_from(&f);
        assert_eq!(
            c2.delay_ms, 4321,
            "截断的配置应回退到滚动备份，而不是默认的 0"
        );
        assert_eq!(c2.icon_size, 41, "整份配置都要回来，不能只回退一部分");

        // 重启 3：文件是空文件
        std::fs::write(&f, "").unwrap();
        let c3 = load_from(&f);
        assert_eq!(c3.delay_ms, 4321, "空文件也要能回退");

        // 重启 4：文件里塞了不是 JSON 的东西
        std::fs::write(&f, "这不是 JSON").unwrap();
        let c4 = load_from(&f);
        assert_eq!(c4.delay_ms, 4321);

        // 坏内容必须留档，不能被下一次保存覆盖掉
        let bad: Vec<_> = std::fs::read_dir(&t.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name().to_string_lossy().contains(".bad-")
            })
            .collect();
        assert!(!bad.is_empty(), "坏配置应该另存一份留档，用户还能手工捞");
    }

    /// 坏配置**且**没有备份时，才允许退到默认 —— 但坏内容仍要留档。
    ///
    /// ⚠ 必须把 APPDATA 整个指到一个空临时目录：真实数据目录里躺着的是
    /// **真机/隔壁测试**留下的合法滚动备份，load_backup_of 会拿它恢复 ——
    /// 那不是本测试要验的「无备份」场景。set_var 是进程级的，所以这里要拿
    /// **两把**锁：`big_lock` 挡住其它读 data_dir() 的 config 测试，
    /// `ENV_LOCK` 是给 main.rs 那侧（写 icons 目录）用的旧约定，一并占住。
    #[test]
    fn falls_back_to_default_only_when_there_is_no_backup() {
        let _serial = big_lock();
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let t = TempDir::new("nobak");
        let f = t.file();
        let _dir_env = DataDirEnv::new(&t.0);
        std::fs::write(&f, "{ this is not json").unwrap();
        let c = load_from(&f);
        assert_eq!(c.delay_ms, Config::default().delay_ms);
        let kept = std::fs::read_dir(&t.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains(".bad-"));
        assert!(kept, "即使没备份，坏内容也要留档");
    }

    /// 保存必须**原子**：任何时刻磁盘上的正式文件都是完整的一份 JSON。
    /// 直接覆盖写的话，写到一半崩溃就留下半截 → 下次启动静默归零。
    #[test]
    fn save_never_leaves_a_half_written_config() {
        let _serial = big_lock();
        let t = TempDir::new("atomic");
        let f = t.file();
        for i in 0..20u32 {
            let mut c = marked();
            c.delay_ms = i;
            save_to(&f, &c);
            // 每一次保存之后，正式文件都必须能原样解析
            let back = load_from(&f);
            assert_eq!(back.delay_ms, i, "第 {i} 次保存后配置读不回来");
            // 且不能留下 .tmp（换名成功的话它应该已经不在了）
            assert!(
                !f.with_extension("json.tmp").exists(),
                "临时文件没被清掉，说明 rename 走了降级路径"
            );
        }
    }

    /// WebDAV 地址的口径（用户拍板）：**配置里只存用户填的根地址**，
    /// 软件自己的子目录（QuickAchieve/）不写进配置，发请求时才补。
    /// 所以老配置里就算带着子目录，读回来也要被还原成根地址。
    #[test]
    fn webdav_url_stores_bare_root_only() {
        let _serial = big_lock();
        let t = TempDir::new("dav");
        let f = t.file();
        // 用户只填根地址 → 原样保留
        let mut c = marked();
        c.webdav_url = "https://dav.jianguoyun.com/dav/".into();
        save_to(&f, &c);
        assert_eq!(load_from(&f).webdav_url, "https://dav.jianguoyun.com/dav/");

        // 老配置带着子目录 → 读回来被还原成根地址（子目录发请求时才补）
        let mut c2 = marked();
        c2.webdav_url = "https://dav.jianguoyun.com/dav/QuickAchieve/".into();
        save_to(&f, &c2);
        assert_eq!(load_from(&f).webdav_url, "https://dav.jianguoyun.com/dav/");
    }

    /// OCR 窗口尺寸：用户拖过就记住，重启后还在（「记忆窗口大小」这条需求）。
    #[test]
    fn ocr_window_size_is_remembered() {
        let _serial = big_lock();
        let t = TempDir::new("ocrwin");
        let f = t.file();
        let mut c = Config::default();
        c.ocr_win_w = 1024;
        c.ocr_win_h = 800;
        save_to(&f, &c);
        let back = load_from(&f);
        assert_eq!((back.ocr_win_w, back.ocr_win_h), (1024, 800));
        assert_eq!(ocr_window_size(&back), (1024.0, 800.0));
    }

    /// 没记录过（0）或值不合理时，必须回落到默认尺寸 ——
    /// 不能把 0 直接当窗口尺寸交给系统，那样窗口会小到看不见。
    #[test]
    fn ocr_window_size_falls_back_when_absent_or_absurd() {
        let _serial = big_lock();
        let mut c = Config::default();
        assert_eq!(
            ocr_window_size(&c),
            (OCR_WIN_DEFAULT_W, OCR_WIN_DEFAULT_H),
            "没记录过应当用默认尺寸"
        );

        for (w, h) in [(0u32, 0u32), (10, 10), (99999, 99999), (800, 0)] {
            c.ocr_win_w = w;
            c.ocr_win_h = h;
            assert_eq!(
                ocr_window_size(&c),
                (OCR_WIN_DEFAULT_W, OCR_WIN_DEFAULT_H),
                "尺寸 {w}x{h} 不合理，应当回落到默认"
            );
        }

        // 边界值要算「合理」，别把用户刚好拖到最小/最大的情况也当垃圾丢掉
        c.ocr_win_w = OCR_WIN_MIN_W as u32;
        c.ocr_win_h = OCR_WIN_MIN_H as u32;
        assert_eq!(ocr_window_size(&c), (OCR_WIN_MIN_W, OCR_WIN_MIN_H));
    }

    /// 「统一图标大小」默认必须是**开**的 —— 用户报的就是图标大小参差不齐，
    /// 默认关掉等于什么都没做。而且它要能正常存取。
    #[test]
    fn unify_icons_defaults_on_and_persists() {
        let _serial = big_lock();
        assert!(Config::default().unify_icons, "默认应当是开启");

        let t = TempDir::new("unify");
        let f = t.file();
        let mut c = Config::default();
        c.unify_icons = false;
        save_to(&f, &c);
        assert!(!load_from(&f).unify_icons, "关掉之后要能读回来");
    }
}

#[cfg(test)]
mod sanitize_tests {
    use super::*;

    /* ⚠ r96：这一摞测试也碰磁盘（save_to / load_from → 间接读 `%APPDATA%`），
     * 所以要和隔壁 `mod tests` 用**同一把**锁。
     *
     * 写成 `super::tests::big_lock()` 而不是自己再 new 一把 Mutex ——
     * 两把锁挡不住同一份进程级状态（`%APPDATA%` 只有一个）。 */
    fn big_lock() -> std::sync::MutexGuard<'static, ()> {
        tests::big_lock()
    }

    fn tmp_file(tag: &str) -> (std::path::PathBuf, TempDirLike) {
        let dir = std::env::temp_dir().join(format!(
            "qs-san-{}-{}",
            tag,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("config.json");
        std::fs::write(&f, "{}").unwrap();
        (f, TempDirLike(dir))
    }

    struct TempDirLike(std::path::PathBuf);
    impl Drop for TempDirLike {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 旧版本设置页存过 `CHN`（「纯中文」），但百度**没有**这个枚举值。
    ///
    /// 只在恢复云端备份那条路上归一是不够的：本地 config.json 同样存着它。
    /// 不归一的后果是设置页两个语言按钮一个都不亮（看着像设置丢了），
    /// 而识别请求又一直返回参数错误 —— 两头都对不上，极难自查。
    #[test]
    fn legacy_chinese_only_is_normalized_on_load() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("lang");
        std::fs::write(&f, r#"{"ocr_lang":"CHN"}"#).unwrap();
        assert_eq!(load_from(&f).ocr_lang, "CHN_ENG");

        // 备份里存着也要归一
        let (f2, _g2) = tmp_file("lang2");
        std::fs::write(&f2, "{ broken").unwrap();
        std::fs::write(f2.with_extension("json.bak"), r#"{"ocr_lang":"CHN"}"#).unwrap();
        assert_eq!(load_from(&f2).ocr_lang, "CHN_ENG");

        // 合法值不能被动到
        let (f3, _g3) = tmp_file("lang3");
        std::fs::write(&f3, r#"{"ocr_lang":"ENG"}"#).unwrap();
        assert_eq!(load_from(&f3).ocr_lang, "ENG");
    }

    /// r47：旧的「双引擎并行识别」开关 → 新的「同时识别」名单。
    ///
    /// 老语义是**写死**的「本地 + 设置里配的那家」(`parallel_engines()`)，所以开关
    /// 为 true 的用户必须迁成 `ocr_multi = ["windows"]`（"额外同时跑本地"）——
    /// 升级前后的识别行为逐字不变，不想要就在新界面里取消勾选。
    ///
    /// ⚠ 开关为 false / 缺字段的用户**绝不能**被塞上本地：那正是用户 r47 报的 bug
    ///   （关掉并行后结果窗里仍冒出一段"本地识别"）。
    #[test]
    fn legacy_parallel_switch_migrates_to_multi_list() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("multi");
        std::fs::write(&f, r#"{"ocr_engine":"siliconflow","ocr_parallel":true}"#).unwrap();
        let c = load_from(&f);
        assert_eq!(c.ocr_multi, vec!["windows"], "老开关该迁成「额外跑本地」");
        assert!(
            !c.ocr_parallel,
            "迁完老开关要落回 false —— 否则每次读配置都会再迁一遍"
        );

        // 幂等：把迁移结果原样写回去再读一次，名单不变、也不重复加
        let once = serde_json::to_string(&c).unwrap();
        std::fs::write(&f, &once).unwrap();
        assert_eq!(load_from(&f).ocr_multi, vec!["windows"]);
        assert_eq!(load_from(&f).ocr_multi.len(), 1, "第二次读不该再迁一遍");

        // 开关 false / 压根没这个键 → 名单保持空
        std::fs::write(&f, r#"{"ocr_engine":"siliconflow","ocr_parallel":false}"#).unwrap();
        assert!(
            load_from(&f).ocr_multi.is_empty(),
            "开关关着却塞进了本地 —— 用户报的就是这个"
        );
        std::fs::write(&f, r#"{"ocr_engine":"siliconflow"}"#).unwrap();
        assert!(load_from(&f).ocr_multi.is_empty());
    }

    /// r47：名单里的脏数据在**读配置**时就清掉 —— 不认识的 id / 默认引擎自己 /
    /// 重复项。这些都是"手改过文件 / 备份来自装了更多引擎的版本"会出现的。
    #[test]
    fn multi_list_is_sanitized_on_load() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("multidirty");
        std::fs::write(
            &f,
            r#"{"ocr_engine":"baidu","ocr_multi":["baidu","没这家","windows","windows"]}"#,
        )
        .unwrap();
        assert_eq!(
            load_from(&f).ocr_multi,
            vec!["windows"],
            "默认引擎自己 / 重复 / 不认识的都该清掉"
        );
    }

    /* ---------- v1.5.16：翻译多引擎 ---------- */

    /// 翻译计划 = 默认引擎 + 同时翻译名单，按**注册表顺序**排（翻译窗里几家
    /// 文本框的左右顺序由此决定），去重；脏 id 一律不计入。
    #[test]
    fn trans_plan_orders_by_registry_and_dedups() {
        let mut c = Config::default();
        c.trans_engine = "deepseek".into();
        c.trans_multi = vec!["moonshot".into(), "没这家".into(), "deepseek".into()];
        // 注册表顺序：siliconflow, zhipu, dashscope, deepseek, moonshot, …
        assert_eq!(
            super::trans_plan(&c),
            vec!["deepseek", "moonshot"],
            "默认引擎在前，额外的那家按注册表顺序跟上"
        );
        // 默认引擎无效（sanitize 会修，但命令路径要能自己兜住）——
        // 此时计划里只剩 multi 里合法的那些，绝不含无效 id
        c.trans_engine = "没这家".into();
        assert_eq!(
            super::trans_plan(&c),
            vec!["deepseek", "moonshot"],
            "默认引擎无效时不该把无效 id 塞进计划"
        );
    }

    /// 各家凭据分 map 存；没填的键读出来是空串（缺省值由注册表补，见
    /// `trans_engines::Creds::model_for`）。
    #[test]
    fn trans_creds_reads_per_engine_maps() {
        let mut c = Config::default();
        c.trans_keys.insert("siliconflow".into(), "sk-x".into());
        c.trans_models.insert("siliconflow".into(), "my-chat".into());
        let cr = super::trans_creds(&c, "siliconflow");
        assert_eq!(cr.key, "sk-x");
        assert_eq!(cr.model, "my-chat");
        assert_eq!(cr.base, "", "没填 base 就是空串，用的时候落注册表预置值");
        // 没配过的家：全空
        let none = super::trans_creds(&c, "zhipu");
        assert!(none.key.is_empty() && none.model.is_empty() && none.base.is_empty());
    }

    /// 老牌那几家的**副凭据**（百度的密钥 / 有道的应用密钥）也分 map 存，
    /// 且和主凭据一样是"没填就是空串"。
    #[test]
    fn trans_secrets_reads_per_engine_maps() {
        let mut c = Config::default();
        c.trans_keys.insert("baidu".into(), "APP123".into());
        c.trans_secrets.insert("baidu".into(), "SECRET".into());
        let cr = super::trans_creds(&c, "baidu");
        assert_eq!(cr.key, "APP123");
        assert_eq!(cr.secret, "SECRET");
        // 谷歌只要一个 Key，没有副凭据
        c.trans_keys.insert("google".into(), "GK".into());
        let g = super::trans_creds(&c, "google");
        assert_eq!(g.key, "GK");
        assert!(g.secret.is_empty());
    }

    /// 读配置时归一：默认引擎 / 同时翻译名单里的脏数据都要清（口径同 OCR）。
    #[test]
    fn trans_lists_are_sanitized_on_load() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("transdirty");
        std::fs::write(
            &f,
            r#"{"trans_engine":"没这家","trans_multi":["没这家","siliconflow","siliconflow"]}"#,
        )
        .unwrap();
        let c = load_from(&f);
        assert_eq!(c.trans_engine, "siliconflow", "不认识的默认引擎落回硅基流动");
        assert_eq!(
            c.trans_multi,
            Vec::<String>::new(),
            "名单里：不认识的清掉、默认引擎自己清掉、重复清掉"
        );
        // 合法值原样保留
        let (f2, _g2) = tmp_file("transok");
        std::fs::write(
            &f2,
            r#"{"trans_engine":"deepseek","trans_multi":["zhipu","moonshot"]}"#,
        )
        .unwrap();
        let c2 = load_from(&f2);
        assert_eq!(c2.trans_engine, "deepseek");
        assert_eq!(c2.trans_multi, vec!["zhipu", "moonshot"]);
    }

    /// 配置文件里完全没有 ocr_accurate 这个键时，必须落到「标准版」。
    ///
    /// 默认高精度是有代价的：那是要付费的接口，没开通的账号一识别就失败，
    /// 而错误信息看着跟「Key 不对」一样。老配置里可能压根没这个字段。
    #[test]
    fn missing_ocr_accuracy_defaults_to_free_tier() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("acc");
        std::fs::write(&f, "{}").unwrap();
        assert!(
            !load_from(&f).ocr_accurate,
            "缺字段时应默认标准版（免费额度），而不是付费的高精度版"
        );
        // 用户自己存了 true 要尊重
        let (f2, _g2) = tmp_file("acc2");
        std::fs::write(&f2, r#"{"ocr_accurate":true}"#).unwrap();
        assert!(load_from(&f2).ocr_accurate);
    }

    /// 收藏内容的 html（带格式）字段：老配置没有它要能读（默认空 = 纯文本
    /// 老路），存了要能原样读回（颜色不能丢）。
    ///
    /// 这条对应「收藏夹文本框文字颜色跟着文本的格式走」：html 是颜色的
    /// 载体，round-trip 丢一个字节用户看到的都是褪色的收藏。
    #[test]
    fn fav_item_html_survives_round_trip_and_defaults_for_legacy() {
        let _serial = big_lock();
        // 老数据：只有 text，没有 html
        let (f, _g) = tmp_file("favhtml");
        std::fs::write(
            &f,
            r#"{"favorites":[{"id":"g1","name":"目录","items":[{"id":"i1","kind":"text","text":"纯文本老数据"}]}]}"#,
        )
        .unwrap();
        let c = load_from(&f);
        let it = find_fav_item(&c.favorites, "i1").expect("条目要能读出来");
        assert_eq!(it.text, "纯文本老数据");
        assert!(it.html.is_empty(), "老数据没有 html 字段，默认必须是空串（走纯文本老路）");

        // 新数据：html 原样读回
        let html = r#"<span style="color:#c00">红字</span>"#;
        let (f2, _g2) = tmp_file("favhtml2");
        let json = format!(
            r#"{{"favorites":[{{"id":"g1","name":"目录","items":[{{"id":"i1","kind":"text","text":"红字","html":{}}}]}}]}}"#,
            serde_json::to_string(html).unwrap()
        );
        std::fs::write(&f2, json).unwrap();
        let c2 = load_from(&f2);
        let it2 = find_fav_item(&c2.favorites, "i1").expect("条目要能读出来");
        assert_eq!(it2.html, html, "带格式内容 round-trip 后一个字节都不能差");
    }

    /// 删掉收藏目录之后，横条上那个 `@fav:<id>` 哨兵必须一起消失。
    ///
    /// 用户报过这个 bug：目录删了，横条里还留着它的位置，渲染出来是一串
    /// 乱码（哨兵名被当引擎名画在格子里）。这里覆盖三层：
    /// - 指向**存活**目录（含二级目录 id）的哨兵要保留；
    /// - 指向**已删**目录的哨兵要剪掉，返回值就是剪掉的个数；
    /// - `fav_panel_sizes` 里对应的键也要清掉（`_root` 不是目录，保留）。
    #[test]
    fn dangling_fav_sentinels_are_pruned() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.favorites = vec![FavGroup {
            id: "g1".into(),
            name: "一级".into(),
            icon: String::new(),
            items: vec![],
            children: vec![FavGroup {
                id: "g1c".into(),
                name: "二级".into(),
                icon: String::new(),
                items: vec![],
                children: vec![],
            }],
        }];
        c.bar_list = vec![
            "百度".into(),
            format!("{}g1", FAV_PREFIX),   // 存活的一级目录 → 留
            format!("{}g1c", FAV_PREFIX),  // 存活的二级目录 → 留
            format!("{}gone", FAV_PREFIX), // 已删目录 → 剪
            "百度翻译".into(),
        ];
        c.fav_panel_sizes
            .insert(format!("{}gone", FAV_PREFIX), vec![300.0, 200.0]);
        c.fav_panel_sizes
            .insert(format!("{}g1", FAV_PREFIX), vec![400.0, 260.0]);
        c.fav_panel_sizes.insert("_root".into(), vec![520.0, 340.0]);

        let pruned = prune_dangling_fav_sentinels(&mut c);
        assert_eq!(pruned, 1, "只该剪掉指向已删目录的那 1 个哨兵");

        assert_eq!(
            c.bar_list,
            vec![
                "百度".to_string(),
                format!("{}g1", FAV_PREFIX),
                format!("{}g1c", FAV_PREFIX),
                "百度翻译".to_string(),
            ],
            "普通引擎与存活目录的哨兵都要原样保留，顺序也不能乱"
        );
        assert!(
            !c.fav_panel_sizes.contains_key(&format!("{}gone", FAV_PREFIX)),
            "已删目录的面板尺寸键是垃圾，必须清掉"
        );
        assert!(
            c.fav_panel_sizes.contains_key(&format!("{}g1", FAV_PREFIX)),
            "存活目录的尺寸要留着"
        );
        assert!(
            c.fav_panel_sizes.contains_key("_root"),
            "`_root` 不算目录，不能被误清"
        );

        // 幂等：再剪一次什么都不该动
        assert_eq!(prune_dangling_fav_sentinels(&mut c), 0);
        // 收藏树整个清空时，所有哨兵都该走
        c.favorites.clear();
        assert_eq!(prune_dangling_fav_sentinels(&mut c), 2);
        assert!(!c.bar_list.iter().any(|n| is_fav_sentinel(n)));
    }

    /// `sanitize()` 是载入配置（本地 / 备份 / 云端恢复 / 导入）的公共入口，
    /// 必须在那一层就把失效哨兵剪掉 —— 否则从这个入口进来的老配置又会带着
    /// 乱码格子出现在横条上。
    #[test]
    fn sanitize_prunes_dangling_sentinels() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("prune");
        let json = format!(
            r#"{{"favorites":[{{"id":"alive","name":"活着"}}],"shortcuts":[{{"id":"g1","kind":"url","target":"https://a.b","name":"直达"}}],"bar_list":["百度","{}alive","{}dead","{}g1","{}ggone"],"fav_panel_sizes":{{"{}dead":[1.0,2.0]}}}}"#,
            FAV_PREFIX, FAV_PREFIX, SHORTCUT_PREFIX, SHORTCUT_PREFIX, FAV_PREFIX
        );
        std::fs::write(&f, json).unwrap();
        let c = load_from(&f);
        assert_eq!(
            c.bar_list,
            vec![
                "百度".to_string(),
                format!("{}alive", FAV_PREFIX),
                // 智能直达：存活的要留、指向已删入口的要剪
                format!("{}g1", SHORTCUT_PREFIX),
            ],
            "载入时就该只剩存活的哨兵（@fav 与 @go 都不能被误剪）"
        );
        assert!(
            c.fav_panel_sizes.is_empty(),
            "指向已删目录的尺寸键应在载入时清掉"
        );
    }

    /// r89：横条里**找不到定义**的引擎名要被剪掉，但**各类哨兵一个都不能误剪**。
    ///
    /// 这条守的是用户报的那个 bug：
    /// 「我之前把一个快捷键引擎加入到了横条，但是现在在引擎库里面我找不到那个
    ///   引擎，但横条里有客观存在这个，我通过搜索方式也搜索不出来。」
    ///
    /// 根因是 `bar_list` 里留着一个孤儿名字 —— `custom_engines` 里没有它、
    /// 内置目录里也没有它，于是引擎库（数据源 = 目录 + custom_engines）看不到、
    /// 搜索也搜不到，只有横条上那一格按名字查不到定义。
    ///
    /// ⚠ 另一半是"**不能剪错**"：分隔线、OCR、识图、外部软件、收藏夹这几类哨兵
    ///   都不是引擎名，各有各的归属校验。我第一版漏了 `@fav:`，
    ///   既有测试 `sanitize_prunes_dangling_sentinels` 立刻变红。
    ///   所以这条测试把**全部五种**哨兵都摆进来一起验。
    /// 横条专项：命中就严格用专项；**没配 / 配了被清空 / 内容全不可用** 一律回退默认。
    ///
    /// 这是用户点名的规则（"专项配置被清空、缺失、校验失败时统一回退到默认"），
    /// 四种情形在这里各钉一条断言。
    #[test]
    fn bar_app_items_override_default_and_fall_back() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.bar_list = vec!["百度".to_string(), SEP.to_string()];
        c.bar_app_items = vec![BarAppItems {
            app: "chrome.exe".to_string(),
            items: vec![BAR_TRANS.to_string(), "百度".to_string()],
        }];

        // ① 命中 → 严格按专项（内容与默认不同）
        let hit = resolve_bar(&c, "chrome.exe");
        assert_eq!(hit.source, "app");
        assert_eq!(hit.items, vec![BAR_TRANS.to_string(), "百度".to_string()]);
        // 大小写不敏感
        assert_eq!(resolve_bar(&c, "Chrome.EXE").source, "app");

        // ② 没有专项的应用 / 取不到进程名 → 默认
        let none = resolve_bar(&c, "firefox.exe");
        assert_eq!(none.source, "default");
        assert_eq!(none.items, c.bar_list);
        assert_eq!(resolve_bar(&c, "   ").source, "default");

        // ③ 专项被清空 → 回退默认，并给出原因
        c.bar_app_items[0].items.clear();
        let empty = resolve_bar(&c, "chrome.exe");
        assert_eq!(empty.source, "default");
        assert_eq!(empty.items, c.bar_list);
        assert!(empty.note.contains("空"), "要给一句回退原因：{}", empty.note);

        // ④ 专项里的名字全都认不出来（校验失败）→ 回退默认
        c.bar_app_items[0].items = vec!["这个引擎不存在".to_string()];
        let bad = resolve_bar(&c, "chrome.exe");
        assert_eq!(bad.source, "default");
        assert_eq!(bad.items, c.bar_list);
        assert!(bad.note.contains("不可用"), "{}", bad.note);
    }

    /// 网格页专项：专项页为空 / 指向已删页 → 回退到**默认页的下标**，
    /// 不是"钉在空页上塞默认内容"（否则页名、页码、编辑目标会互相矛盾）。
    #[test]
    fn grid_app_page_falls_back_to_default_page() {
        let mut c = Config::default();
        c.grid_pages = vec![
            GridPage { id: "p1".into(), name: "默认".into(), items: vec!["百度".into()] },
            GridPage { id: "p2".into(), name: "空页".into(), items: vec![] },
            GridPage { id: "p3".into(), name: "工作".into(), items: vec!["Google".into()] },
        ];
        c.grid_default_page = "p1".into();
        c.grid_app_pages = vec![GridAppPage { app: "code.exe".into(), page: "p2".into() }];

        // 专项页是空的 → 回默认页
        let empty = resolve_grid_page(&c, "code.exe");
        assert_eq!(empty.index, 0, "回退时下标必须是默认页");
        assert_eq!(empty.resolved.source, "default");
        assert_eq!(empty.resolved.items, vec!["百度".to_string()]);
        assert!(empty.resolved.note.contains("空"), "{}", empty.resolved.note);

        // 换成有内容的一页 → 严格用它
        c.grid_app_pages[0].page = "p3".into();
        let ok = resolve_grid_page(&c, "code.exe");
        assert_eq!(ok.index, 2);
        assert_eq!(ok.id, "p3");
        assert_eq!(ok.resolved.source, "app");
        assert_eq!(ok.resolved.items, vec!["Google".to_string()]);

        // 绑定的页被删了 → 回默认页
        c.grid_app_pages[0].page = "gone".into();
        let gone = resolve_grid_page(&c, "code.exe");
        assert_eq!(gone.index, 0);
        assert!(gone.resolved.note.contains("不存在"), "{}", gone.resolved.note);

        // 没绑的应用 → 默认页
        let other = resolve_grid_page(&c, "other.exe");
        assert_eq!(other.resolved.source, "default");
        assert_eq!(other.index, 0);
    }

    /// 横条专项的归一：空名/重复绑定/认不出的项/剪空之后整条绑定 都要清掉。
    #[test]
    fn bar_app_items_normalize_prunes_and_drops_empty() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.bar_app_items = vec![
            BarAppItems { app: "   ".into(), items: vec!["百度".into()] },
            BarAppItems {
                app: " a.exe ".into(),
                items: vec!["百度".into(), "   ".into(), "不存在的引擎".into(), "百度".into()],
            },
            BarAppItems { app: "A.EXE".into(), items: vec!["Google".into()] },
            BarAppItems { app: "b.exe".into(), items: vec!["不存在的引擎".into()] },
        ];
        normalize_bar_app_items(&mut c);
        assert_eq!(c.bar_app_items.len(), 1, "空名/重复/剪空 都要丢掉");
        assert_eq!(c.bar_app_items[0].app, "a.exe");
        assert_eq!(c.bar_app_items[0].items, vec!["百度".to_string()]);
    }

    /// **两类组件互不影响**：给某应用配了横条专项，它的网格页仍然是默认页；反之亦然。
    #[test]
    fn bar_and_grid_bindings_are_independent() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.grid_pages = vec![GridPage { id: "p1".into(), name: "默认".into(), items: vec!["百度".into()] }];
        c.grid_default_page = "p1".into();
        c.bar_app_items = vec![BarAppItems {
            app: "vscode.exe".into(),
            items: vec![BAR_TRANS.to_string()],
        }];
        assert_eq!(resolve_bar(&c, "vscode.exe").source, "app");
        assert_eq!(
            resolve_grid_page(&c, "vscode.exe").resolved.source,
            "default",
            "横条配了专项，不该把网格页也变成专项"
        );

        // 反过来：只绑网格页
        c.bar_app_items.clear();
        c.grid_app_pages = vec![GridAppPage { app: "vscode.exe".into(), page: "p1".into() }];
        assert_eq!(resolve_bar(&c, "vscode.exe").source, "default");
        // 绑的就是默认页 → 展示跟默认一致（且不会因为"页为空"回退）
        assert_eq!(resolve_grid_page(&c, "vscode.exe").index, 0);
    }

    /// 「格子文字」（`grid_show_label`）：老配置里没有这个键，必须读成**显示名称** ——
    /// 缺字段就当 false 的话，升级后所有格子会突然只剩图标，用户以为内容丢了。
    #[test]
    fn grid_show_label_defaults_to_true() {
        let c: Config = serde_json::from_str("{}").expect("空配置也要能读");
        assert!(c.grid_show_label, "老配置默认显示名称");
        let c2: Config =
            serde_json::from_str(r#"{"grid_show_label":false}"#).expect("显式关掉要能读");
        assert!(!c2.grid_show_label);
    }

    /// 老配置（只有 `grid_list`）升级后必须**自动变成一页**，内容原样保留。
    /// 这条是"升级不丢格子"的底线 —— 跳过了用户打开网格页会看到一片空白。
    #[test]
    fn grid_pages_migrate_from_legacy_list() {
        let mut c = Config::default();
        c.grid_list = vec!["百度".to_string(), "Google".to_string()];
        let changed = normalize_grid_pages(&mut c);
        assert!(changed >= 1, "补页要算一次改动");
        assert_eq!(c.grid_pages.len(), 1);
        assert_eq!(c.grid_pages[0].id, "p1");
        assert_eq!(c.grid_pages[0].items, vec!["百度", "Google"]);
        assert_eq!(c.grid_default_page, "p1");
        // 归一之后 grid_list 是默认页的镜像
        assert_eq!(c.grid_list, vec!["百度", "Google"]);
        // 幂等
        assert_eq!(normalize_grid_pages(&mut c), 0);
    }

    /// 应用 → 绑定的匹配优先级：**精确 > 通配；通配里模式更长 > 更短；都不中就没命中**。
    /// 用户明确要求把冲突规则说清楚，这条测试就是那份规则的执行版本。
    ///
    /// ⚠ 这里断言的是 `pick_grid_app_index`（"命中哪一条绑定"），**不是**最终显示哪一页 ——
    /// "绑到的页是空的 → 回退默认页"是展示规则，在 `resolve_grid_page` 里，由它自己的
    /// 测试覆盖。以前这里测的是一个只做前半段的 `pick_grid_page()`，那个函数线上没人用、
    /// 与 `resolve_grid_page` 又算同一件事，已经删掉；规则本身换到这里钉。
    #[test]
    fn grid_app_binding_prefers_exact_then_longest_wildcard() {
        let mut c = Config::default();
        c.grid_pages = vec![
            GridPage { id: "p1".into(), name: "默认".into(), items: vec![] },
            GridPage { id: "p2".into(), name: "短通配".into(), items: vec![] },
            GridPage { id: "p3".into(), name: "精确".into(), items: vec![] },
            GridPage { id: "p4".into(), name: "长通配".into(), items: vec![] },
        ];
        c.grid_default_page = "p1".into();
        c.grid_app_pages = vec![
            GridAppPage { app: "*chrome*".into(), page: "p2".into() },
            GridAppPage { app: "chrome.exe".into(), page: "p3".into() },
            GridAppPage { app: "*chrome.exe".into(), page: "p4".into() },
        ];
        // 精确匹配（第 2 条）赢过两条通配
        assert_eq!(pick_grid_app_index(&c, "chrome.exe"), Some(1));
        // 大小写不敏感
        assert_eq!(pick_grid_app_index(&c, "Chrome.EXE"), Some(1));
        // 只有通配命中时，长的那条赢（*chrome.exe 比 *chrome* 具体）
        assert_eq!(pick_grid_app_index(&c, "my-chrome.exe"), Some(2));
        // 只命中短通配
        assert_eq!(pick_grid_app_index(&c, "chrome-helper"), Some(0));
        // 都不中 / 空应用名 → 没有命中（由调用方决定回退到默认页）
        assert_eq!(pick_grid_app_index(&c, "firefox.exe"), None);
        assert_eq!(pick_grid_app_index(&c, ""), None);
    }

    /// 归一必须清掉"指向已删除页"的应用绑定，并且默认页无效时回落到第一页。
    #[test]
    fn normalize_prunes_dangling_app_bindings_and_fixes_default() {
        let mut c = Config::default();
        c.grid_pages = vec![GridPage { id: "p1".into(), name: String::new(), items: vec![] }];
        c.grid_default_page = "gone".into();
        c.grid_app_pages = vec![
            GridAppPage { app: "a.exe".into(), page: "p1".into() },
            GridAppPage { app: "b.exe".into(), page: "nope".into() },   // 页不存在
            GridAppPage { app: "  ".into(), page: "p1".into() },        // 空应用名
            GridAppPage { app: "A.EXE".into(), page: "p1".into() },     // 大小写重复
        ];
        normalize_grid_pages(&mut c);
        assert_eq!(c.grid_pages[0].name, "网格页 1", "空名字要补一个");
        assert_eq!(c.grid_default_page, "p1", "默认页失效要回落到第一页");
        assert_eq!(c.grid_app_pages.len(), 1, "悬空/空名/重复绑定都要清掉");
        assert_eq!(c.grid_app_pages[0].app, "a.exe");
    }

    /// v2.23.80：`@trans` 的成员资格必须听用户的 —— 移出之后重启不能又被补回。    ///
    /// 用户原话：「我在设置引擎，横条上的引擎这一部分，我把它移出之后，软件
    /// 重启它竟然又会出现在横条上。」根因是 `ensure_trans_bar_sentinel` 只看
    /// `trans_enable`，每次启动都往 `bar_list` 里补 `@trans`。`@img` 早就有
    /// `img_add_to_bar` 挡着这一手，`@trans` 当年漏了。
    #[test]
    fn trans_bar_sentinel_respects_user_removal() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.bar_list.retain(|n| n != BAR_TRANS);

        // 用户移出过 → 不许补
        c.trans_add_to_bar = false;
        assert!(!ensure_trans_bar_sentinel(&mut c), "移出过就不该补");
        assert!(!c.bar_list.iter().any(|n| n == BAR_TRANS));

        // 没移出过（老配置 / 新装）→ 照旧补一根
        c.trans_add_to_bar = true;
        assert!(ensure_trans_bar_sentinel(&mut c), "没移出过就该补");
        assert!(c.bar_list.iter().any(|n| n == BAR_TRANS));

        // 总开关关着时，怎么都不补
        let mut off = Config::default();
        off.bar_list.retain(|n| n != BAR_TRANS);
        off.trans_enable = false;
        off.trans_add_to_bar = true;
        assert!(!ensure_trans_bar_sentinel(&mut off));
    }

    /// v2.23.80：老配置里没有 `transAddToBar` 这个键，得靠一次性推断补上
    /// 「用户早就移出过」这件事 —— 而且**只跑一次**，之后完全听用户的。
    ///
    /// 不这么做的话，升级后的第一次启动会把用户之前移出的翻译按钮又塞回去，
    /// 用户看到的仍然是「重启又出现了」。
    #[test]
    fn infer_trans_bar_preference_runs_once() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.trans_bar_migrated = false;
        c.bar_list.retain(|n| n != BAR_TRANS);

        assert!(infer_trans_bar_preference(&mut c));
        assert!(!c.trans_add_to_bar, "老配置里没有 @trans = 用户移出过");
        assert!(c.trans_bar_migrated);

        // 用户手动加回来之后再跑迁移，不能把偏好改回去
        c.trans_add_to_bar = true;
        assert!(!infer_trans_bar_preference(&mut c));
        assert!(c.trans_add_to_bar, "迁移只跑一次，之后完全听用户的");
    }

    #[test]
    fn prune_undefined_bar_engines_prunes_orphans_only() {
        let _serial = big_lock();
        let mut c = Config::default();
        // 一个真实的内置引擎（从目录里取，避免写死名字后目录改了测试就挂）
        let builtin = crate::engines::engines()
            .keys()
            .next()
            .cloned()
            .expect("内置引擎目录不该是空的");
        c.custom_engines = vec![CustomEngine {
            name: "我的自定义".into(),
            kind: EngineKind::Hotkey,
            hotkey: "alt+v".into(),
            ..Default::default()
        }];
        c.bar_list = vec![
            builtin.clone(),
            "我的自定义".to_string(),
            "这个引擎没有定义".to_string(),        // ← 孤儿，该剪
            "   ".to_string(),                     // ← 空白名，该剪
            SEP.to_string(),
            BAR_OCR.to_string(),
            BAR_IMG.to_string(),
            BAR_TRANS.to_string(),
            // v2.6.1：`@wrap` 漏登记在本白名单之外，用户把「包裹符号」加到横条上
            // 之后，下一次 sanitize / 重启就被当孤儿剪掉 —— 表现就是
            // 「加到横条了，重启一下又没了」。这条断言专门看着它。
            BAR_WRAP.to_string(),
            format!("{}abc", APP_PREFIX),
            format!("{}xyz", FAV_PREFIX),
        ];

        let pruned = prune_undefined_bar_engines(&mut c);
        assert_eq!(pruned, 2, "只该剪掉孤儿与空白名这两个");

        assert!(c.bar_list.contains(&builtin), "内置引擎要留着");
        assert!(c.bar_list.iter().any(|n| n == "我的自定义"), "自定义引擎要留着");
        for keep in [
            SEP.to_string(),
            BAR_OCR.to_string(),
            BAR_IMG.to_string(),
            BAR_TRANS.to_string(),
            BAR_WRAP.to_string(),
            format!("{}abc", APP_PREFIX),
            format!("{}xyz", FAV_PREFIX),
        ] {
            assert!(
                c.bar_list.contains(&keep),
                "哨兵「{keep}」被误剪了 —— 会导致横条上那一格无故消失"
            );
        }

        // 幂等：干净的数据再剪一次不该动
        assert_eq!(prune_undefined_bar_engines(&mut c), 0);
    }

    /// v2.13.1：**绑定模型的格子**（`@ocr:baidu` / `@ocr:a+b` / `@img:<id>` /
    /// `@trans:<id>`）也必须算"横条的一等成员"。
    ///
    /// 这条守的是用户报的「多选模型无法真正生效」里的一条来路：这些名字在网格里
    /// 一直能用，但横条那三处判据（准入 / 归一 / 渲染）只认裸哨兵 ——
    ///   · 设置页「加到横条」被后端静默拒掉（点了没反应）；
    ///   · 硬写进配置的，下次读配置被当孤儿**删掉**（加了、重启没了）。
    #[test]
    fn bound_model_sentinels_are_bar_members() {
        let _serial = big_lock();
        // 判据本身
        assert!(is_model_sentinel("@ocr:baidu"));
        assert!(is_model_sentinel("@ocr:windows+baidu"), "多绑定也是合法哨兵");
        assert!(is_model_sentinel("@img:yandex"));
        assert!(is_model_sentinel("@trans:baidu+google"));
        assert!(!is_model_sentinel("@ocr"), "裸哨兵归 is_bar_sentinel 管");
        assert!(!is_model_sentinel("@ocr:"), "只有冒号没有 id 不算");
        assert!(!is_model_sentinel("baidu"));
        assert!(!is_model_sentinel("@qr:x"), "别的功能前缀不归它");

        // 归一化不再把它们当孤儿剪掉
        let mut c = Config::default();
        c.bar_list = vec![
            "@ocr:baidu".to_string(),
            "@ocr:windows+baidu".to_string(),
            "@img:yandex".to_string(),
            "@trans:baidu+google".to_string(),
        ];
        assert_eq!(prune_undefined_bar_engines(&mut c), 0, "绑定格子被误剪了");
        assert_eq!(c.bar_list.len(), 4);
        assert!(bar_member_defined(&c, "@ocr:windows+baidu"));
    }

    /// v2.23.3：`@any`（**万能框选**）必须是横条 / 网格页的一等成员。
    ///
    /// 守的是同一个坑（新增哨兵忘了加白名单，历史上绊过三次）：
    ///   · `is_bar_sentinel` 漏了它 → 硬写进配置的条目读一次就被当孤儿**剪掉**
    ///     （用户看到的是"加了、重启没了"）；
    ///   · `toggle_bar_engine_impl` 的准入链漏了它 → 设置页「＋ 加进横条」
    ///     被后端静默拒掉（点了没反应、列表也不变）。
    ///
    /// 这两处是**两个**独立的判据，只补一处仍然会坏，所以分别断言。
    #[test]
    fn universal_capture_sentinel_is_bar_member() {
        let _serial = big_lock();
        // ① 配置层判据
        assert!(is_bar_sentinel(BAR_ANY), "is_bar_sentinel 不认 @any");
        assert!(!is_model_sentinel(BAR_ANY), "@any 不绑定具体模型，不该进这张表");

        // ② 归一化不会把它当孤儿剪掉
        let mut c = Config::default();
        c.bar_list = vec!["百度".to_string(), BAR_ANY.to_string()];
        assert_eq!(prune_undefined_bar_engines(&mut c), 0, "@any 被误剪了");
        assert_eq!(c.bar_list.len(), 2);
        assert!(bar_member_defined(&c, BAR_ANY));

        // ③ 用户**不能**建一个同名引擎来顶掉它（渲染时哨兵分支先命中）
        assert!(reserved_sentinel_name(BAR_ANY).is_some(), "@any 没被保留名挡住");
        assert!(reserved_sentinel_name(BAR_OCR).is_some(), "旧行为不能退化");
        assert!(reserved_sentinel_name(BAR_QRMAKE).is_some(), "@qrmake 也要挡");
        assert!(reserved_sentinel_name("百度").is_none(), "普通名字不该被挡");
    }

    /// 「空壳自定义引擎」的补救：**只认回种类，绝不删、绝不摘横条**。
    ///
    /// 用户原话（2026-10-22）：「这两个是快捷键引擎呀……你不能把它给删掉啊！
    /// 所以没显示是很严重的问题」—— 那次事故的根因是云端备份覆盖（已由
    /// `merge_restored_custom_engines` 堵住），这里只做补救与兜底：
    ///   ① 有按键、种类丢了  → 认回快捷键类（救回来）
    ///   ② 全空              → **原样留着**（定义、横条位置都不动；横条画成
    ///      「待补全」的格子，设置页标红，等用户补）
    ///   ③ 正常的搜索类      → 原样留着
    ///   ④ 快捷键类没按键    → 同 ②
    /// 网格快捷键：默认值 + 迁移 + 拒收 Ctrl+C。
    ///
    /// 三件事一起测，因为它们是同一条需求的三个面（"别再把系统复制抢走"）：
    ///   · 默认值是 ctrl+shift+g，不是 ctrl+c；
    ///   · 老配置里的 ctrl+c 读出来就被换掉（否则界面显示 Ctrl+C 却按不动）；
    ///   · 判据函数本身认得大小写 / 前后空格（用户手改配置时不会带出漏网之鱼）。
    #[test]
    fn grid_hotkey_default_is_not_copy() {
        let _serial = big_lock();
        let c = Config::default();
        assert_eq!(c.grid_hotkey, "ctrl+shift+g", "默认唤起键不能是系统复制");
        assert!(grid_hotkey_allowed(&c.grid_hotkey));

        assert!(!grid_hotkey_allowed("ctrl+c"));
        assert!(!grid_hotkey_allowed("  Ctrl+C  "));
        assert!(grid_hotkey_allowed("ctrl+shift+c"), "带 Shift 的不算复制");
        assert!(grid_hotkey_allowed("ctrl+alt+c"));
        assert!(grid_hotkey_allowed("ctrl+shift+g"));

        let mut old = Config::default();
        old.grid_hotkey = "ctrl+c".into();
        assert!(migrate_legacy_grid_hotkey(&mut old), "老配置应当被迁移");
        assert_eq!(old.grid_hotkey, "ctrl+shift+g");

        // 已经合法的值不要动（幂等）
        assert!(!migrate_legacy_grid_hotkey(&mut old), "迁移必须是幂等的");
        assert_eq!(old.grid_hotkey, "ctrl+shift+g");
    }

    #[test]
    fn repair_dead_custom_engines_recovers_kind_only() {
        let _serial = big_lock();
        let mut c = Config::default();
        c.custom_engines = vec![
            CustomEngine {
                name: "有按键但种类丢了".into(),
                url: String::new(),
                kind: EngineKind::Search,
                hotkey: "alt+v".into(),
                ..Default::default()
            },
            CustomEngine {
                name: "空壳".into(),
                url: String::new(),
                kind: EngineKind::Search,
                hotkey: String::new(),
                ..Default::default()
            },
            CustomEngine {
                name: "正常的搜索类".into(),
                url: "https://example.com/s?q=%s".into(),
                kind: EngineKind::Search,
                ..Default::default()
            },
            CustomEngine {
                name: "没按键的快捷键".into(),
                kind: EngineKind::Hotkey,
                hotkey: String::new(),
                ..Default::default()
            },
        ];
        let bar_before = vec![
            "空壳".to_string(),
            "没按键的快捷键".to_string(),
            "正常的搜索类".to_string(),
            "有按键但种类丢了".to_string(),
            SEP.to_string(),
        ];
        c.bar_list = bar_before.clone();
        c.recent_engines = vec!["空壳".to_string(), "正常的搜索类".to_string()];

        assert_eq!(repair_dead_custom_engines(&mut c), 1, "只该救回 1 条");

        // 定义一条都不删
        assert_eq!(c.custom_engines.len(), 4, "自定义引擎的定义不能被删掉");

        let rescued = c
            .custom_engines
            .iter()
            .find(|e| e.name == "有按键但种类丢了")
            .expect("救回来的那条还在");
        assert_eq!(rescued.kind, EngineKind::Hotkey, "种类要认回快捷键类");
        assert_eq!(rescued.hotkey, "alt+v", "按键序列要原样留着");
        assert!(rescued.url.is_empty(), "快捷键类的地址保持空串");

        // 横条 / 最近使用**一个字都不许动** —— 用户明确说过不能删
        assert_eq!(c.bar_list, bar_before, "bar_list 不能被这条补救逻辑改动");
        assert!(
            c.recent_engines.iter().any(|n| n == "空壳"),
            "最近使用也不能被摘"
        );

        // 幂等
        assert_eq!(repair_dead_custom_engines(&mut c), 0);
    }

    /// 外部软件地址的三类正当形态都要放行：网页、软件自己的协议、
    /// 本机程序路径。这是用户原话「输入目标软件的 URL」能落地的前提。
    #[test]
    fn app_url_validation_accepts_three_shapes() {
        for ok in [
            "https://example.com",
            "http://example.com/path?q=1",
            "weixin://",
            "obsidian://open?vault=x",
            "steam://run/570",
            "file:///C:/App/app.exe",
            "file://srv/share/app.exe",
            "thunder://abcdef",
        ] {
            assert!(
                validate_app_url(ok).is_ok(),
                "正当地址被误拦：{ok} -> {:?}",
                validate_app_url(ok)
            );
        }
    }

    /// 拦下来的每一种都有真实事故背景：不带协议的点不开、javascript:
    /// 是脚本载体、ms-msdt:/search-ms: 是 Windows 上出了名的漏洞入口、
    /// 空格会把地址截断。错误信息必须是给用户看的中文。
    #[test]
    fn app_url_validation_rejects_bad_shapes() {
        for bad in [
            "",
            "   ",
            "www.example.com",             // 不带协议
            "javascript:alert(1)",
            "JavaScript:alert(1)",         // 大小写也要拦
            "data:text/html,hi",
            "blob:xxx",
            "about:blank",
            "chrome://settings",
            "ms-msdt:/id",
            "search-ms:query=x",
            "https://",                    // 有协议没主机
            "http://",
            "https://exa mple.com",        // 中间带空格
            "1https://example.com",        // 协议名不是字母开头
            "ht tp://example.com",
        ] {
            let e = validate_app_url(bad)
                .err()
                .unwrap_or_else(|| panic!("危险地址被放行了：{bad:?}"));
            assert!(!e.is_empty(), "错误信息不能是空的（要显示给用户）");
            assert!(
                e.chars().any(|c| c as u32 > 127),
                "错误信息应该是中文，用户看得懂：{bad:?} -> {e}"
            );
        }
    }

    /// 超长地址只可能是误粘贴 —— 2048 是上限，差一个字符都不行。
    #[test]
    fn app_url_rejects_overlong() {
        let ok = format!("https://example.com/{}", "a".repeat(2048 - 20));
        assert!(validate_app_url(&ok).is_ok(), "贴着上限的正当地址被误拦");
        let bad = format!("https://example.com/{}", "a".repeat(2048));
        assert!(validate_app_url(&bad).is_err(), "超过上限的地址必须拦下");
    }

    /// 二维码那两格必须是**合法的横条成员**，而且互不相等。
    ///
    /// 这条守的是 v2.12.2 新加的「生成」入口：`@qrmake` 只要在
    /// `is_bar_sentinel` / `toggle_bar_engine` 任何一处漏掉，用户在设置页点
    /// 「＋ 加到横条」就会被后端当成不认识的引擎拒掉 —— 界面表现是
    /// "点了没反应、列表也不变"，且**没有任何报错**，非常难查。
    #[test]
    fn qr_sentinels_are_distinct_and_valid() {
        assert_ne!(BAR_QR, BAR_QRMAKE, "解析和生成必须是两格");
        assert!(is_bar_sentinel(BAR_QR));
        assert!(is_bar_sentinel(BAR_QRMAKE));
        // 别把它们误算进其它哨兵家族（前缀不同，但这条要钉住回归）
        assert!(!is_wrap_sentinel(BAR_QRMAKE));
        assert!(!is_text_sentinel(BAR_QRMAKE));
        assert!(!is_fav_sentinel(BAR_QRMAKE));
        assert!(!is_app_sentinel(BAR_QRMAKE));
    }

    /// 单项包裹哨兵（`@wrap:<key>`）：和 `@txt:<op>` 同一套口径。
    ///
    /// 这一条守的是"用户加的单项包裹会不会被当成乱码剥掉"：
    /// `bar_member_defined` / `open_bar_item` 两处都要认它，漏一处就表现为
    /// 「设置里加上了、横条上没有」。
    #[test]
    fn wrap_sentinel_recognizes_pairs_only() {
        // 12 组符号的 key 全部放行
        for k in [
            "double", "single", "corner", "title", "angle", "paren", "square",
            "curly", "lenticular", "ascii_double", "ascii_single", "backtick",
        ] {
            let n = format!("@wrap:{k}");
            assert!(is_wrap_sentinel(&n), "{n} 应该被认成单项包裹");
            assert!(is_bar_sentinel(&n), "{n} 应该是合法的横条成员");
        }
        // 整颗「包裹符号」当然也合法
        assert!(is_bar_sentinel(BAR_WRAP));
        // 冒号后面是空的、只有前缀、别的哨兵都不算
        for bad in ["@wrap", "@wrap:", "@wraptitle", "@txt:trim", "@ocr", "wrap:title"] {
            assert!(!is_wrap_sentinel(bad), "{bad} 不该被认成单项包裹");
        }
        // 反过来：单项包裹不能被误认成文本处理（两者前缀不同，但这条要钉住）
        assert!(!is_text_sentinel("@wrap:title"));
    }

    /// `clean_app` 是「新建引擎」表单的服务端关卡：名字（空/太长/撞分隔线
    /// 标记/撞保留名/带控制字符/重名）和地址两头都要拦。
    #[test]
    fn clean_app_rejects_bad_names_and_duplicates() {
        let mut cfg = Config::default();
        cfg.apps = vec![ExternalApp {
            id: "a1".into(),
            name: "微信".into(),
            url: "weixin://".into(),
            kind: "open".into(),
            args: String::new(),
            admin: false,
        }];

        // 名字的各种死法
        for bad in ["", "   ", &"x".repeat(25), "a|b", "@ocr", "a\nb"] {
            let e = clean_app(&cfg, bad, "https://example.com", "open", None)
                .err()
                .unwrap_or_else(|| panic!("坏名字被放行了：{bad:?}"));
            assert!(!e.is_empty());
        }
        // 重名（同一台机器上两个「微信」用户分不清）
        assert!(clean_app(&cfg, "微信", "https://example.com", "open", None).is_err());
        // 编辑自己时不该被自己的名字挡住
        assert!(clean_app(&cfg, "微信", "weixin://", "open", Some("a1")).is_ok());
        // 改名成别人的名字仍然要拦
        assert!(clean_app(&cfg, "微信", "weixin://", "open", Some("zz")).is_err());

        // 正当输入：trim 后落库，id 由调用方用 new_app_id 补
        let app = clean_app(&cfg, "  网易云  ", " https://music.163.com ", "open", None)
            .expect("正当输入被误拦");
        assert_eq!(app.name, "网易云", "名字要 trim 后再存");
        assert_eq!(app.url, "https://music.163.com", "地址也要 trim");
        assert!(app.id.is_empty(), "id 不归 clean_app 管（调用方现生成）");
        assert_eq!(app.kind, "open");
    }

    /// #135：类型（搜索/打开）与地址必须自洽 —— 和 engines.json 的 kind
    /// 不变量同一条契约：搜索类带 %s、打开类不带。
    #[test]
    fn clean_app_enforces_kind_url_contract() {
        let cfg = Config::default();
        // 搜索类必须带 %s
        assert!(clean_app(&cfg, "百科", "https://baike.baidu.com/item/%s", "search", None).is_ok());
        assert!(clean_app(&cfg, "百科", "https://baike.baidu.com/", "search", None).is_err());
        // 打开类禁带 %s
        assert!(clean_app(&cfg, "网易云", "https://music.163.com", "open", None).is_ok());
        assert!(clean_app(&cfg, "网易云", "https://music.163.com/%s", "open", None).is_err());
        // 空 kind = 老调用方：按 url 现推
        let app = clean_app(&cfg, "网易云", "https://music.163.com", "", None).unwrap();
        assert_eq!(app.kind, "open");
        let app = clean_app(&cfg, "百科", "https://baike.baidu.com/item/%s", "", None).unwrap();
        assert_eq!(app.kind, "search");
        // 乱填的类型直接拦
        assert!(clean_app(&cfg, "网易云", "weixin://", "其他", None).is_err());
    }

    /// v2.23.128：本机程序路径的识别口径 —— 裸路径（含空格）、UNC、file:// + %20。
    #[test]
    fn app_local_path_recognizes_native_targets() {
        assert_eq!(
            app_local_path(r"C:\Program Files\eudic\eudic.exe").as_deref(),
            Some(r"C:\Program Files\eudic\eudic.exe")
        );
        assert_eq!(
            app_local_path(r#""C:\Program Files\eudic\eudic.exe""#).as_deref(),
            Some(r"C:\Program Files\eudic\eudic.exe"),
            "设置页允许把路径连引号一起粘进来"
        );
        assert_eq!(
            app_local_path("file:///C:/Program%20Files/eudic/eudic.exe").as_deref(),
            Some(r"C:\Program Files\eudic\eudic.exe")
        );
        assert_eq!(
            app_local_path("file://C:/App/app.exe").as_deref(),
            Some(r"C:\App\app.exe")
        );
        assert_eq!(
            app_local_path(r"\\server\share\app.exe").as_deref(),
            Some(r"\\server\share\app.exe")
        );
        assert_eq!(app_local_path("C:/App/app.exe").as_deref(), Some("C:/App/app.exe"));
        assert_eq!(app_local_path("https://example.com"), None);
        assert_eq!(app_local_path("weixin://"), None);
    }

    /// kind 为空的老数据：本机程序的搜索词在 args 里，不能只看 url。
    #[test]
    fn app_kind_full_counts_args_placeholder() {
        assert_eq!(app_kind_full("C:/eudic.exe", "", "-w {query}"), "search");
        assert_eq!(app_kind_full("C:/eudic.exe", "", "-w %s"), "search");
        assert_eq!(app_kind_full("C:/eudic.exe", "", "--new-window"), "open");
        assert_eq!(app_kind_full("https://x/?q=%s", "", ""), "search");
        assert_eq!(app_kind_full("C:/eudic.exe", "open", "-w {query}"), "open");
        assert_eq!(app_kind("C:/eudic.exe", ""), "open");
    }

    /// v2.23.128：本机程序带启动参数 / 管理员；网页仍守旧契约。
    #[test]
    fn clean_app_full_accepts_local_program_args_and_admin() {
        let cfg = Config::default();
        let dir = std::env::temp_dir();
        let exe = dir.join(format!("qa app {} .exe", std::process::id()));
        std::fs::write(&exe, b"stub").unwrap();
        let path = exe.to_string_lossy().to_string();

        let app = clean_app_full(&cfg, "欧路词典", &path, "search", "-w {query}", true, None)
            .expect("本机程序搜索类被误拦");
        assert_eq!(app.url, path.trim_matches('"').trim());
        assert_eq!(app.args, "-w {query}");
        assert!(app.admin);

        // 本机搜索：args 没占位符 → 拦
        assert!(clean_app_full(&cfg, "欧路词典", &path, "search", "", false, None).is_err());
        // 本机打开：args 带占位符 → 拦
        assert!(clean_app_full(&cfg, "欧路词典", &path, "open", "-w {query}", false, None).is_err());
        // 网页带参数 / 管理员 → 拦
        assert!(clean_app_full(&cfg, "网页", "https://example.com", "open", "--flag", false, None).is_err());
        assert!(clean_app_full(&cfg, "网页", "https://example.com", "open", "", true, None).is_err());
        // 不存在的程序 → 拦，且提示带上路径
        let missing = dir.join("qa-definitely-missing-xyz.exe");
        let e = clean_app_full(&cfg, "没有", &missing.to_string_lossy(), "open", "", false, None)
            .unwrap_err();
        assert!(e.contains("找不到这个程序"), "报错要给人话：{e}");

        let _ = std::fs::remove_file(&exe);
    }

    /// id 必须不撞：横条哨兵按 id 钉，撞了就是两个格子抢同一个软件。
    #[test]
    fn new_app_ids_do_not_collide() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..500 {
            let id = new_app_id();
            assert!(!id.is_empty(), "id 不能为空");
            assert!(id.len() <= 12, "id 太长了：{id}");
            assert!(
                id.chars().all(|c| c.is_ascii_alphanumeric()),
                "id 会进横条哨兵和文件名，只准字母数字：{id}"
            );
            assert!(seen.insert(id.clone()), "id 撞了：{id}");
        }
    }

    /// 删软件后，横条里那根 `@app:<id>` 哨兵必须跟着消失。
    ///
    /// 不剪的话设置页「横条上的引擎」会把 `@app:xxxx` 原文当引擎名显示 ——
    /// 用户看到的就是乱码（收藏夹哨兵踩过的坑，同款病根）。
    #[test]
    fn dangling_app_sentinels_are_pruned() {
        let mut c = Config::default();
        c.apps = vec![
            ExternalApp {
                id: "a1".into(),
                name: "微信".into(),
                url: "weixin://".into(),
                kind: "open".into(),
                args: String::new(),
                admin: false,
            },
            ExternalApp {
                id: "a2".into(),
                name: "网易云".into(),
                url: "https://music.163.com".into(),
                kind: "open".into(),
                args: String::new(),
                admin: false,
            },
        ];
        c.bar_list = vec![
            "百度".into(),
            app_sentinel("a1"),        // 存活 → 留
            app_sentinel("a2"),        // 存活 → 留
            app_sentinel("gone"),      // 已删软件 → 剪
            app_sentinel(""),          // 空 id 也是悬空 → 剪
            "百度翻译".into(),
            "|".into(),                // 分隔线哨兵不是 app 哨兵，不能误伤
            "@ocr".into(),             // OCR 哨兵同理
        ];

        let pruned = prune_dangling_app_sentinels(&mut c);
        assert_eq!(pruned, 2, "只该剪掉指向已删软件的那 2 根");
        assert_eq!(
            c.bar_list,
            vec![
                "百度".to_string(),
                app_sentinel("a1"),
                app_sentinel("a2"),
                "百度翻译".to_string(),
                "|".to_string(),
                "@ocr".to_string(),
            ],
            "普通引擎、存活哨兵和别的哨兵都要原样保留，顺序也不能乱"
        );

        // 幂等：再剪一次什么都不该动
        assert_eq!(prune_dangling_app_sentinels(&mut c), 0);
        // 软件清空时所有 app 哨兵都该走，别的哨兵一个不碰
        c.apps.clear();
        assert_eq!(prune_dangling_app_sentinels(&mut c), 2);
        assert!(!c.bar_list.iter().any(|n| is_app_sentinel(n)));
        assert_eq!(c.bar_list.len(), 4, "普通引擎和别的哨兵要留着");
    }

    /// 和收藏夹哨兵一样：**载入配置时**（本地 / 备份 / 云端恢复 / 导入）
    /// 就要把悬空 app 哨兵剪掉，别等它冒到横条上。
    #[test]
    fn sanitize_prunes_dangling_app_sentinels() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("appprune");
        let json = format!(
            r#"{{"apps":[{{"id":"alive","name":"活着","url":"weixin://"}}],"bar_list":["百度","{}alive","{}dead"]}}"#,
            APP_PREFIX, APP_PREFIX
        );
        std::fs::write(&f, json).unwrap();
        let c = load_from(&f);
        assert_eq!(
            c.bar_list,
            vec!["百度".to_string(), format!("{}alive", APP_PREFIX)],
            "载入时就该只剩存活的哨兵"
        );
        assert_eq!(c.apps.len(), 1, "apps 本身要能读回来");
    }

    /// 老配置里**没有** `apps` 这个键（`#[serde(default)]` 的职责）：
    /// 读出来是空 Vec，横条上一个 `@app:` 都不会多出来。
    #[test]
    fn legacy_config_without_apps_still_loads() {
        let _serial = big_lock();
        let (f, _g) = tmp_file("applegacy");
        std::fs::write(&f, r#"{"bar_list":["百度","Google"]}"#).unwrap();
        let c = load_from(&f);
        assert!(c.apps.is_empty(), "老配置没有 apps，默认应为空");
        assert_eq!(c.bar_list, vec!["百度", "Google"]);
    }

    /// 备份命名的**唯一口径**：本地落盘与云端上传必须同名。
    ///
    /// 用户反馈原话：「本地备份的文件名是 config(2026-10-12 23-06-22).QuickAchieve，
    /// 而备份到云端的文件名是 quickachieve-backup.json，这完全对不上」。
    /// 现在两边都从 `backup_name` 出，这条断言就是"再也不会岔开"的护栏。
    #[test]
    fn backup_name_is_the_single_source_of_truth() {
        let stamp = "2026-10-12 23-06-22";
        assert_eq!(backup_name(stamp), "config(2026-10-12 23-06-22).QuickAchieve");
    }

    /// v2.15.0 更名：新后缀写、**新旧后缀都认**。
    ///
    /// 只认新后缀的后果是"升级之后老备份在列表里全消失"（用户以为是软件把备份删了）；
    /// 只认旧后缀则新备份不参与裁剪。两者必须同时成立，这条测试把口径钉死。
    #[test]
    fn backup_suffix_accepts_renamed_and_legacy() {
        let _serial = big_lock();
        // 新名字
        assert!(backup_name_has_ext("config(2026-11-01 10-00-00).QuickAchieve"));
        assert!(backup_name_has_ext("config.auto(2026-11-01 10-00-00).QuickAchieve"));
        assert!(is_manual_backup("config(2026-11-01 10-00-00).QuickAchieve"));
        assert!(is_rolling_backup(std::path::Path::new(
            "config.auto(2026-11-01 10-00-00).QuickAchieve"
        )));
        // 更名前的老名字：照样能列出来、能恢复、能参与"只留最近 N 份"
        assert!(backup_name_has_ext("config(2026-10-12 23-06-22).QuickSearch"));
        assert!(is_manual_backup("config(2026-10-12 23-06-22).QuickSearch"));
        assert!(is_rolling_backup(std::path::Path::new(
            "config.auto(2026-10-12 23-06-22).QuickSearch"
        )));
        // 不是备份的东西不许混进来
        assert!(!backup_name_has_ext("config.json"));
        assert!(!backup_name_has_ext("config(2026-10-12 23-06-22).txt"));
        assert!(!backup_name_has_ext("config(2026-10-12 23-06-22).QuickAchieve.bak"));
    }

    /// 滚动备份**绝不能**跟「立即备份」同名。
    ///
    /// `save_to` 每次保存都会把同目录里旧的滚动备份删掉 —— 一旦两者同名，
    /// 用户手动做的备份会被下一次改设置顺手删光，那是灾难性的。
    #[test]
    fn rolling_backup_never_collides_with_manual_backup() {
        let stamp = "2026-10-12 23-06-22";
        let roll = rolling_backup_name(stamp);
        let manual = backup_name(stamp);
        assert_ne!(roll, manual, "两族备份文件名撞了");
        assert!(
            is_rolling_backup(std::path::Path::new(&roll)),
            "滚动备份没被 is_rolling_backup 认出来"
        );
        assert!(
            !is_rolling_backup(std::path::Path::new(&manual)),
            "手动备份被误判成滚动备份 → 下次保存会被删掉"
        );
        assert!(is_manual_backup(&manual));
        assert!(!is_manual_backup(&roll));
    }

    /// 恢复前快照的新老两种名字都要认。
    #[test]
    fn snapshot_names_are_recognized() {
        assert!(is_snapshot("config.before-webdav(2026-10-12 23-06-22).QuickAchieve"));
        assert!(is_snapshot("config.before-webdav-3.json"));
        assert!(!is_snapshot("config(2026-10-12 23-06-22).QuickAchieve"));
    }

    /// r54 栽过的坑：`#[serde(default)]` 用在 `Vec<String>` 上时，serde 取的是
    /// `Vec::default()`（**空数组**），不是 `Default for Config` 里那份名单。
    ///
    /// 后果：升级用户（config.json 里没有 `img_engines` 这个键）读进来是空名单，
    /// 设置页「要搜哪些引擎」一格勾选都不亮 —— 虽然 `img_plan` 有"名单空就退回
    /// DEFAULT_ENGINES"的兜底（识图照旧能用），但界面和行为不一致，用户只会觉得
    /// "这功能是不是坏的"。所以改为显式 `default = "default_img_engines"`。
    ///
    /// 这条断言把"老配置 → 默认两家能直接用的引擎"钉住，也是**升级路径**的回归测试。
    /// r70 默认值换成「Yandex + SauceNAO」—— 两家都实测"框选完直接出结果"
    /// （Yandex 返回 cbirId 直接开结果页；SauceNAO 回真结果页）。百度在 r70
    /// 复测中上传固定被拒（反爬升级），退出默认名单（留着，失败会自动退回
    /// 打开它的上传页）。**这里跟着改是因为默认值真的换了，不是把测试改绿。**
    #[test]
    fn 老配置升级后识图默认名单还在() {
        let old = r#"{"trigger_select":true,"ocr_enable":true}"#;
        let cfg: Config = serde_json::from_str(old).expect("老配置应当能解析");
        assert_eq!(
            cfg.img_engines,
            vec!["yandex".to_string(), "saucenao".to_string()],
            "老配置升级后应当预勾两家打开就能用的引擎"
        );
        assert_eq!(cfg.img_default_engine, "", "默认引擎默认不设");
        assert!(cfg.img_enable, "识图总开关默认开");
        assert!(cfg.img_add_to_bar, "识图入口默认加到横条");
    }

    /// 名单里带未知 id 也必须在**读配置阶段**就活得下去（归一在使用端做）。
    ///
    /// 读阶段**不做**去重/归一：`serde_json::from_str` 原样解析（重复 id 也留着），
    /// 归一交给 `imgsearch::normalize_list` —— 这样 `config_view` 发出去的那份
    /// 才是干净名单，而配置对象本身不被悄悄改掉（保存时不会把用户数据改瘦）。
    /// r59：样本里的 `lens` 已经不在注册表里了，换成在册的 `sogou`。
    /// 这条测的是"读阶段原样留、使用端才归一"，与具体是哪一家无关。
    /// r72：`sogou` / `bing` 出册，样本换成仍在册的 `yandex` / `baidu`
    /// （同一个意图：未知的丢掉、重复的合并、顺序按注册表）。
    #[test]
    fn 老配置里的未知引擎id不炸() {
        let old = r#"{"img_engines":["nope","yandex","yandex","baidu"]}"#;
        let cfg: Config = serde_json::from_str(old).expect("应当能解析");
        assert_eq!(
            cfg.img_engines,
            vec!["nope".to_string(), "yandex".to_string(), "yandex".to_string(), "baidu".to_string()],
            "读配置阶段原样留下（含重复与未知 id）"
        );
        // 归一由使用端做：去掉未知的 nope、重复项合并且按注册表顺序排
        let norm = imgsearch::normalize_list(&cfg.img_engines);
        assert_eq!(norm, vec!["yandex".to_string(), "baidu".to_string()],
            "归一后：未知 id 丢掉、重复项合并且按注册表顺序");
    }

    /* ---------------- r56：最近使用 ---------------- */

    /// 老配置升级：两个新键都不在文件里，读进来应当是「空名单 + 默认 10 个」。
    /// 这两个默认值直接决定用户第一次打开「更多引擎」面板看到什么 ——
    /// 名单空 = 那一栏整段不显示（renderRecentSection 里 `if (!names.length) return`），
    /// 10 = 真有时最多摆 10 颗。
    #[test]
    fn 老配置升级后最近使用是空名单默认十档() {
        let old = r#"{"trigger_select":true}"#;
        let cfg: Config = serde_json::from_str(old).expect("老配置应当能解析");
        assert!(cfg.recent_engines.is_empty(), "没记录过就不该有最近使用");
        assert_eq!(cfg.recent_max, 10, "默认档位是 10 个");
    }

    /// `recentMax` 只认 5/10/15/20 四档。这是**封闭集合**而不是范围夹取 ——
    /// 设置页就给这四个数（用户原话），接受 0 会让那一栏整个消失（看着像坏了），
    /// 接受 1000 等于把全表又抄一遍，"最近"的意义就没了。
    #[test]
    fn recent_max只认四档() {
        assert_eq!(normalize_recent_max(5), 5);
        assert_eq!(normalize_recent_max(10), 10);
        assert_eq!(normalize_recent_max(15), 15);
        assert_eq!(normalize_recent_max(20), 20);
        // 其余一律退回 10
        assert_eq!(normalize_recent_max(0), 10, "0 会让那一栏消失，不能收");
        assert_eq!(normalize_recent_max(1), 10);
        assert_eq!(normalize_recent_max(7), 10);
        assert_eq!(normalize_recent_max(100), 10, "1000 颗就不是「最近」了");
    }

    /// 记一笔：同名去重、**最新排最前**、空串忽略。
    /// "最新排最前"这个方向是刻意选的 —— push 到尾部的话，每一处展示都得记得
    /// reverse 一次，漏一处顺序就整个反了。
    #[test]
    fn 记一笔时同名去重且最新的排最前() {
        let mut cfg = Config::default();
        cfg.bar_list = vec!["百度".into(), "Google".into(), "必应".into()];
        note_recent_engine(&mut cfg, "百度");
        note_recent_engine(&mut cfg, "Google");
        note_recent_engine(&mut cfg, "百度"); // 再用一次百度 → 它该回到最前
        assert_eq!(cfg.recent_engines, vec!["百度".to_string(), "Google".to_string()],
            "同名只出现一次，且最近一次排最前");
        // 空白串不该进名单（否则面板会画一颗没有名字的格子）
        note_recent_engine(&mut cfg, "   ");
        assert_eq!(cfg.recent_engines.len(), 2, "空白串被忽略");
    }

    /// r57 改：`normalize_recent` **不再按"配置里认不认识"过滤**。
    ///
    /// 旧版本这里会剔掉 `bar_list` 里没有的名字，本意是"清理跨机器恢复备份时
    /// 带过来的、这台机器上没有的引擎"。但它把一件更要紧的事弄坏了：
    /// **面板里点过、但没固定到横条上的引擎全被当成"不认识"删掉了** ——
    /// 而"最近使用"这一栏存在的意义恰恰就是"捞回那些没固定在横条上的引擎"。
    /// 用户点了十几次，那一栏永远是空的，这就是他报的
    /// 「哪怕我点击了一些其他的没有放在横条里的引擎进行使用，之后也
    ///   没有出现最近使用」。
    ///
    /// 现在只**去重**（保留最近那一次）。"名字在引擎表里查不到"由前端
    /// `renderRecentSection` 兜底（查不到就跳过，不给一颗点了没反应的格子）。
    ///
    /// 这条测试钉的是**新语义**：不认识的、没固定在横条上的名字都**留着**。
    #[test]
    fn 最近使用不按配置认不认识过滤() {
        let mut cfg = Config::default();
        cfg.bar_list = vec!["百度".into()];
        cfg.recent_engines = vec![
            "百度".into(),
            "已删除的引擎".into(),
            "百度".into(), // 重复项该合掉
            "Google".into(), // 不在 bar_list 里 —— r57 起**保留**
        ];
        let n = normalize_recent(&mut cfg);
        assert_eq!(n, 1, "只该合掉那一个重复项");
        assert_eq!(
            cfg.recent_engines,
            vec!["已删除的引擎".to_string(), "百度".to_string(), "Google".to_string()],
            "顺序保持原样，只去重；不认识的、没固定到横条的都不许删"
        );
    }

    /// 自定义引擎和外部软件点过之后当然也要留在名单里（它们同样是"引擎"）。
    /// r57 起这一点更简单了 —— 压根不做存在性过滤，谁点过就记谁。
    #[test]
    fn 自定义引擎和外部软件都留着() {
        let mut cfg = Config::default();
        cfg.custom_engines = vec![CustomEngine {
            name: "我的小站".into(),
            url: "https://example.com/?q=%s".into(),
            category: String::new(),
            kind: EngineKind::Search,
            hotkey: String::new(),
            ..Default::default()
        }];
        cfg.apps = vec![ExternalApp {
            id: "a1".into(),
            name: "小软件".into(),
            url: "https://example.com/?q=%s".into(),
            kind: "search".into(),
            args: String::new(),
            admin: false,
        }];
        cfg.recent_engines = vec!["我的小站".into(), "小软件".into(), "不明物体".into()];
        let n = normalize_recent(&mut cfg);
        assert_eq!(n, 0, "没有重复项，一个都不该删");
        assert_eq!(
            cfg.recent_engines,
            vec!["我的小站".to_string(), "小软件".to_string(), "不明物体".to_string()]
        );
    }

    /// 名单长度有上限：它是**使用记录**，不该无限增长把 config.json 撑坏。
    #[test]
    fn 最近使用名单长度有上限() {
        let mut cfg = Config::default();
        for i in 0..300 {
            cfg.bar_list.push(format!("引擎{i}"));
        }
        for i in 0..300 {
            note_recent_engine(&mut cfg, &format!("引擎{i}"));
        }
        assert!(cfg.recent_engines.len() <= 200, "名单不许无上限增长，实际 {}",
            cfg.recent_engines.len());
    }

    /// 整条链的回归：`sanitize` 之后名单**原样保留**（只去重），
    /// 不认识的名字不会被悄悄抹掉。
    /// 这条钉的是"读配置 → 归一 → 用"三处接得上，而不是只测归一函数本身。
    #[test]
    fn sanitize不会清掉最近使用() {
        let raw = r#"{"recent_engines":["不存在的引擎","百度","百度"],"bar_list":["百度"]}"#;
        let mut cfg: Config = serde_json::from_str(raw).expect("应当能解析");
        let n = normalize_recent(&mut cfg);
        assert_eq!(n, 1, "只该合掉那个重复的「百度」");
        assert_eq!(
            cfg.recent_engines,
            vec!["不存在的引擎".to_string(), "百度".to_string()],
            "不认识的名字也要留着（前端查不到会跳过，但后端不许删用户的使用记录）"
        );
    }

    /// 2026-10-23：横条「自己收起来」两条阈值的读入归一。
    ///
    /// 配置文件是明文可编辑的，也可能是老版本/别的机器恢复过来的 ——
    /// `bar_idle_sec: 99999`（永远不收）和 `bar_away_px: -20`（一动就收）都得夹回去；
    /// 而 **0 是"关掉这条"的合法值**，不能被当成非法值改回默认。
    #[test]
    fn sanitize_clamps_bar_auto_hide_thresholds() {
        let _serial = big_lock();
        let c = Config::default();
        /* `bar_need_text` 的默认值**便携版和正式版不同**：
         * 正式版 true（没取到文字就不弹，防误触）；便携测试版 false
         * （测试时要能随时把横条叫出来看，不该被"没取到文字"挡住）。
         * 这条断言原先把 true 写死，于是便携构建下必然红 —— 现在跟着同一
         * 个开关走，两边都对。 */
        /* v2.23.10：默认值统一成 **true**（三处对齐：Config::default / serde / 前端）。
         * 这条断言原来跟着 `QS_LITE_PORTABLE` 走，现在不再区分构建。 */
        let expect_need_text = true;
        assert_eq!(
            (c.bar_idle_sec, c.bar_away_px, c.bar_need_text),
            (5, 400, expect_need_text),
            "默认值：5 秒无操作收起 / 鼠标移远 400px 收起 / 没取到文字就不弹"
        );

        let mut bad = Config::default();
        bad.bar_idle_sec = 99_999;
        bad.bar_away_px = -20;
        let bad = sanitize(bad);
        assert_eq!(bad.bar_idle_sec, 300, "离谱的秒数要夹到 300");
        assert_eq!(bad.bar_away_px, 400, "负数要回到默认值");

        let mut off = Config::default();
        off.bar_idle_sec = 0;
        off.bar_away_px = 0;
        let off = sanitize(off);
        assert_eq!(
            (off.bar_idle_sec, off.bar_away_px),
            (0, 0),
            "0 = 不收起，是合法值，不能夹掉"
        );
    }

    /// 2026-10-24：横条弹出位置（文字上方 / 下方）的读入归一。
    ///
    /// 默认是「上方」（沿袭老行为）；白名单外的一律回默认，空串也是。
    #[test]
    fn sanitize_normalizes_bar_pos() {
        let _serial = big_lock();
        let c = Config::default();
        assert_eq!(c.bar_pos, "above", "默认弹在文字上方（老行为）");
        assert_eq!(normalize_bar_pos("below"), "below");
        assert_eq!(normalize_bar_pos("above"), "above");
        assert_eq!(normalize_bar_pos(""), "above", "空串回默认");
        assert_eq!(normalize_bar_pos("left"), "above", "白名单外回默认");

        let mut bad = Config::default();
        bad.bar_pos = "下面".to_string();
        let bad = sanitize(bad);
        assert_eq!(bad.bar_pos, "above", "手改的脏值要夹回默认");

        // 合法值原样保留（用 struct 更新语法构造，免得 clippy 念
        // field_reassign_with_default —— 那一票老测试已经在念了，不添新的）
        let below = sanitize(Config {
            bar_pos: "below".to_string(),
            ..Default::default()
        });
        assert_eq!(below.bar_pos, "below", "合法值原样保留");
    }

    /// v2.14.0：横条触发方式（`always` / `ctrl`）—— 默认、归一、兼容三件事。
    ///
    /// 这条测试守着三个"一旦搞错就很难被发现"的点：
    /// ① 默认必须是 `always`（升级上来的用户没有按 Ctrl 划字的习惯，
    ///    默认给 ctrl 等于"升级完横条就不弹了"）；
    /// ② 老配置里**没有这个键**时也必须解析成 `always`（serde 默认），
    ///    而不是解析失败 → 整份配置退回默认 → 用户设置全丢；
    /// ③ 脏值（`true` / `1` / 大小写 / 空串）一律回 `always`，不允许出现
    ///    第三个值 —— 那会让 main.rs 那条判据悄悄变成"两种方式都不弹"。
    #[test]
    fn bar_trigger_mode_defaults_and_normalizes() {
        let _serial = big_lock();
        assert_eq!(
            Config::default().bar_trigger_mode,
            BAR_TRIGGER_ALWAYS,
            "默认必须是老行为（选中即弹）"
        );

        // 老配置：整段 JSON 里没有 barTriggerMode 这个键
        let old: Config = serde_json::from_str(
            r#"{"ocr_engine":"baidu","bar_need_text":true,"filter_mode":"off"}"#,
        )
        .expect("老配置必须能解析（新字段有 serde default）");
        assert_eq!(
            old.bar_trigger_mode, BAR_TRIGGER_ALWAYS,
            "老配置升级上来要保持原来的行为"
        );

        // 两个合法值
        assert_eq!(normalize_bar_trigger_mode("always"), "always");
        assert_eq!(normalize_bar_trigger_mode("ctrl"), "ctrl");
        assert_eq!(normalize_bar_trigger_mode("  CTRL  "), "ctrl", "大小写/空白要容忍");

        // 脏值一律回 always（宁可多弹，也不能让横条再也不弹）
        for bad in ["", "true", "1", "ctrlDown", "hold", "下面"] {
            assert_eq!(
                normalize_bar_trigger_mode(bad),
                BAR_TRIGGER_ALWAYS,
                "非法值「{bad}」必须回到 always"
            );
        }

        // sanitize 也走同一条口径（读配置 / 恢复备份）
        let dirty = sanitize(Config {
            bar_trigger_mode: "ctrl_down".to_string(),
            ..Default::default()
        });
        assert_eq!(dirty.bar_trigger_mode, BAR_TRIGGER_ALWAYS, "脏值要夹回默认");

        let kept = sanitize(Config {
            bar_trigger_mode: BAR_TRIGGER_CTRL.to_string(),
            ..Default::default()
        });
        assert_eq!(kept.bar_trigger_mode, BAR_TRIGGER_CTRL, "合法值原样保留");
    }
}

#[cfg(test)]
mod v75_sentinel_tests {
    use super::{is_bar_sentinel, BAR_FAVQUICK};

    #[test]
    fn favquick_is_a_first_class_bar_member() {
        assert!(is_bar_sentinel(BAR_FAVQUICK));
        assert!(is_bar_sentinel("@ocr"));
        assert!(!is_bar_sentinel("@favquick-typo"));
    }
}

#[cfg(test)]
mod prune_tests {
    use super::*;

    /// 备份轮转现在只有一条规则：按时间留最新 `keep` 份。
    /// 这里把三种备份族混在一起，确认排序看的是**括号里的时间戳**，
    /// 而不是文件名前缀（`config(` 排在 `config.auto(` 前面会排错）。
    #[test]
    fn keeps_newest_ten_and_leaves_foreign_files_alone() {
        let _serial = tests::big_lock();
        let dir = std::env::temp_dir().join(format!(
            "qs-prune-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..13 {
            let stamp = format!("2026-11-{:02} 10-00-00", i + 1);
            let name = if i % 2 == 0 {
                rolling_backup_name(&stamp)
            } else {
                backup_name(&stamp)
            };
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::write(
            dir.join("config.before-restore(2026-10-01 00-00-00).QuickAchieve"),
            b"x",
        )
        .unwrap();
        std::fs::write(
            dir.join("config.broken(2026-10-02 00-00-00).QuickSearch"),
            b"x",
        )
        .unwrap();
        std::fs::write(dir.join("keep-me.txt"), b"user file").unwrap();

        let removed = prune_backups(&dir, MAX_BACKUPS);
        assert_eq!(removed, 5, "15 份备份族文件，留 10 份、删 5 份");

        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
            .collect();
        left.sort();
        assert_eq!(left.len(), 11, "10 份备份 + 1 个用户文件");
        assert!(left.iter().any(|n| n == "keep-me.txt"), "非备份文件不能碰");
        assert!(
            !left.iter().any(|n| n.contains("2026-11-01")),
            "最旧的一份应被删掉"
        );
        assert!(
            left.iter().any(|n| n.contains("2026-11-13")),
            "最新的一份必须保留"
        );
        assert!(
            !left.iter().any(|n| n.contains("2026-10-01")),
            "最旧的恢复前快照也在淘汰范围内"
        );
        assert!(
            !left.iter().any(|n| n.contains("2026-10-02")),
            "旧版 QuickSearch 的坏配置存档同样参与淘汰"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/* ══════════════════════════════════════════════════════════════════════
 * v3.0.3：异步去抖写盘（H1）的测试
 *
 * 这条链有三个必须钉住的性质，错一个就是"用户改了设置重启后回滚"：
 *   ① 槽里只留**最新**一份（去抖合并，不是一份份排队）；
 *   ② `flush_saves()` 之后磁盘上一定是最新那份；
 *   ③ 同步 `save()` 之前会把排队中的旧快照**丢掉**，不会被回头覆盖。
 * ══════════════════════════════════════════════════════════════════════ */
#[cfg(test)]
mod writer_tests {
    use super::*;

    struct Tmp(std::path::PathBuf);

    impl Tmp {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "qs-writer-{}-{}",
                tag,
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn file(&self) -> std::path::PathBuf {
            self.0.join("config.json")
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn marked(theme: &str) -> Config {
        let mut c = Config::default();
        c.theme = theme.to_string();
        c.delay_ms = 4321;
        c
    }

    /// 槽是纯数据结构，直接测：后来的快照必须顶掉前面的，而不是排队。
    #[test]
    fn slot_keeps_only_the_newest_snapshot() {
        let mut slot = Slot {
            pending: None,
            busy: false,
            want: Want::Debounce,
        };
        assert!(slot.pending.is_none());
        slot.pending = Some(marked("a"));
        slot.pending = Some(marked("b"));
        slot.pending = Some(marked("c"));
        let got = slot.pending.take().expect("槽里应当有快照");
        assert_eq!(got.theme, "c", "只许留最新的一份");
        assert!(slot.pending.is_none(), "取走之后槽必须空");
    }

    /// 没有任何待写内容时 `flush_saves` / `drain_writer` 必须**立刻**返回
    /// （它们被放在退出路径和每次读盘前，卡住就是整个界面卡住）。
    #[test]
    fn flush_and_drain_return_immediately_when_idle() {
        let _serial = super::tests::big_lock();
        // 先把槽清干净，避免受同进程里别的测试影响
        drain_writer();
        let t0 = std::time::Instant::now();
        flush_saves();
        drain_writer();
        assert!(
            t0.elapsed() < std::time::Duration::from_millis(100),
            "空闲时不该等去抖窗口：{:?}",
            t0.elapsed()
        );
    }

    /// 端到端：连着塞三份快照 → flush → 磁盘上必须是**最后**那份。
    ///
    /// 顺带验证"合并"：三份快照只该产生一次写盘（滚动备份只有一份新文件），
    /// 而不是三份。这里放宽到 1~3 份 —— 机器卡到 200ms 以上时去抖窗口可能
    /// 真的被跨过去，那是性能问题不是正确性问题，不该让测试偶发红。
    #[test]
    fn deferred_writes_land_the_newest_snapshot() {
        let _serial = super::tests::big_lock();
        assert!(!is_locked(), "锁写状态下 save_deferred 会退回同步写真路径，测试不能跑");
        crate::PROBE.store(false, Ordering::SeqCst);
        let t = Tmp::new("newest");
        *WRITER_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.file());
        drain_writer();

        save_deferred(&marked("a"));
        save_deferred(&marked("b"));
        save_deferred(&marked("c"));
        flush_saves();

        let back = load_from(&t.file());
        assert_eq!(back.theme, "c", "磁盘上必须是最后一份快照");
        assert_eq!(back.delay_ms, 4321, "其余字段也要原样落盘");

        let backups = std::fs::read_dir(&t.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .ends_with(".QuickAchieve")
            })
            .count();
        assert!(
            (1..=3).contains(&backups),
            "三份快照应当被合并成极少数几次写盘，实际备份份数：{backups}"
        );

        *WRITER_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
        drain_writer();
    }

    /// 同步写盘是权威：排队中的旧快照必须被丢掉，不能在同步写盘**之后**
    /// 回头覆盖 —— 那会把"刚从备份恢复"的结果悄悄回滚。
    #[test]
    fn sync_save_discards_the_queued_stale_snapshot() {
        let _serial = super::tests::big_lock();
        assert!(!is_locked(), "锁写状态下 save_deferred 会退回同步写真路径，测试不能跑");
        crate::PROBE.store(false, Ordering::SeqCst);
        let t = Tmp::new("drain");
        *WRITER_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.file());
        drain_writer();

        // 排队一份"旧"的
        save_deferred(&marked("stale"));
        // 同步写盘前先 drain（`save()` 内部就是这么做的），再自己写一份"新"的
        drain_writer();
        assert!(save_to(&t.file(), &marked("fresh")));
        // 再等一个去抖窗口，确认写盘线程不会把 stale 补写上来
        flush_saves();
        std::thread::sleep(DEBOUNCE + std::time::Duration::from_millis(120));
        flush_saves();

        let back = load_from(&t.file());
        assert_eq!(back.theme, "fresh", "同步写盘的结果不能被旧快照覆盖");

        *WRITER_TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
        drain_writer();
    }
}
