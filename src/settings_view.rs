//! 设置页配置视图（v2.23.111 从 main 拆出）。
//!
//! 把 `config::Config` 投影成前端 `CONF` 需要的 JSON：只读，不锁、不落盘。
//! `config_view()` / `defaults_view()` 两个命令仍留 main，共用这一份实现。
//!
//! # v3.0.5：按窗口脱敏
//!
//! `config_view_of` 产出的那份是**全量**视图 —— 备份 / 导出 / 恢复 / 设置页
//! 都要它（备份里本来就该有 Key 和密码，否则换机器恢复不回来）。
//!
//! 但它同时也是**配置广播**和 `get_config` 的返回值，而那两条路要发给全部
//! 12 个窗口：横条、OCR 结果窗、翻译窗、二维码窗、图标编辑器、锁屏、更新窗、
//! 框选窗、提示条、网格预览 —— 这些窗口**没有一个**需要 OCR Key、WebDAV 密码、
//! GitHub 令牌或备份密码，却每一个都拿到了一份明文。任何页面只要打一句
//! `JSON.stringify(window.CONF)` 就能把它们全带走（DevTools、截图、崩溃上报、
//! 第三方脚本……）。
//!
//! 所以新增 `mask_credentials` / `drop_heavy` 两步收口：
//!
//! * `mask_credentials`：凭据换成空串，另附 `xxxSet` 布尔告诉前端"到底填没填"
//!   （翻译窗的"缺 Key / 缺密钥"提示靠它，不能因为脱敏就误报）；
//! * `drop_heavy`：`dirIcons`（icons 目录扫出来的默认图，上限 6 MB data URL）
//!   和 `favorites`（收藏树，里面也塞 data URL）只有**横条**和**设置页**真的
//!   会读，其余 10 个窗口发了纯属浪费 —— 每次广播多序列化 6 MB。

use crate::{config, ocr_engines, trans_engines};
use serde_json::{json, Map, Value};

pub(crate) fn trans_creds_view(cfg: &config::Config) -> Value {
    let mut m = Map::new();
    for e in trans_engines::ENGINES {
        let c = config::trans_creds(cfg, e.id);
        m.insert(
            e.id.to_string(),
            json!({ "key": c.key, "secret": c.secret, "base": c.base, "model": c.model }),
        );
    }
    Value::Object(m)
}


pub(crate) fn ocr_creds_view(cfg: &config::Config) -> Value {
    let mut m = Map::new();
    for e in ocr_engines::ENGINES {
        let c = crate::ocr_creds(cfg, e.id);
        m.insert(
            e.id.to_string(),
            json!({ "key": c.key, "secret": c.secret, "base": c.base, "model": c.model }),
        );
    }
    Value::Object(m)
}


pub(crate) fn config_view_of(cfg: &config::Config) -> Value {
    build_view(cfg, true)
}

/// v3.0.9：**轻量视图** —— 结果与 `drop_heavy(redact(config_view_of(cfg)))`
/// 等价，但**不做** icons 目录扫描 / dataURL 克隆（那是最贵的一步：最多
/// 256 张图、6 MB base64）。给"其余窗口"用：广播时如果开着的窗口里既没有
/// 设置页也没有横条，直接走这条路，省掉整趟图标扫描。
pub(crate) fn config_view_lite(cfg: &config::Config) -> Value {
    let mut v = build_view(cfg, false);
    mask_credentials(&mut v);
    drop_heavy(&mut v);
    v
}

fn build_view(cfg: &config::Config, heavy: bool) -> Value {
    let mut ov = Map::new();
    // `overrideIcons` 是用户显式配的少量图（且走 mtime 缓存），轻量视图也保留
    // —— 与 `drop_heavy` 的口径一致（它只清 `dirIcons` / `favorites`）。
    for (name, file) in cfg.overrides.iter() {
        if let Some(url) = crate::icon_data_url_cached(&config::icons_dir().join(file), file) {
            ov.insert(name.clone(), Value::String(url));
        }
    }
    // #138：icons 目录里「文件名 = 引擎名」的默认图标（用户原话：读取
    // AppData\Roaming\QuickAchieve\icons 里的自定义图标，设为对应引擎的默认图标）。
    // 优先级：overrideIcons（图库显式挑的）> 这里的 dirIcons > 引擎自带
    // iconFile > 字母徽标。已被 overrides 引用的文件跳过（它已经在 ov 里，
    // 再进 dirIcons 只会让同一份图在两条通道里各出现一次）。
    let mut di: Map<String, Value> = Map::new();
    if heavy {
        let claimed: std::collections::HashSet<String> = cfg.overrides.values().cloned().collect();
        let mut dir_bytes: usize = 0;
        for (stem, path) in config::dir_icon_defaults() {
            if di.len() >= 256 || dir_bytes >= 6 * 1024 * 1024 {
                break; // 防呆：icons 目录被谁当下载目录使，也不能把配置广播撑爆
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()).map(|s| s.to_string())
            else {
                continue;
            };
            if claimed.contains(&fname) {
                continue;
            }
            if di.contains_key(&stem) {
                continue; // 同名多扩展名只取排序后的第一个，结果稳定
            }
            if let Some(url) = crate::icon_data_url_cached(&path, &fname) {
                dir_bytes += url.len();
                di.insert(stem, Value::String(url));
            }
        }
    }
    let uo: Map<String, Value> = cfg
        .url_overrides
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let ais: Map<String, Value> = cfg
        .ai_suffixes
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    json!({
        "version": config::VERSION,
        // 开发者 / 这一版的构建时间：「关于」页要显示（用户明确要求）。
        // 构建时间由 build.rs 在编译期算好注入（config::BUILT_AT 的注释里
        // 说明了为什么不用 exe 的 mtime）。
        "developer": config::DEVELOPER,
        "builtAt": config::BUILT_AT,
        // 调试构建标记：QS_DEBUG=1 时前端会打开自动化用的坐标上报等辅助逻辑。
        // 正式启动不会带上，前端那条路也就永不执行。
        "debug": crate::win::test_escape_flag("QS_DEBUG"),
        // 内建自检开关：QS_SELFTEST=1 时设置页会自己把真实控件点一遍并上报结果，
        // 用于开发期真机验证。正式启动不带。
        "selftest": crate::win::test_escape_flag("QS_SELFTEST"),
        "triggerSelect": cfg.trigger_select,
        "triggerCopy": cfg.trigger_copy,
        "notifyFeature": cfg.notify_feature,
        // 右下角提示显示几秒（v2.6.8：内置提示，时长自己做主）
        "notifySeconds": cfg.notify_seconds,
        // 网格页（Ctrl+C）：快捷键、行列、单元格尺寸、内容项
        "gridHotkey": cfg.grid_hotkey,
        // v2.23.6：热键撞车时只激发本软件（吞掉按键，不传给别的程序）
        "hotkeyExclusive": cfg.hotkey_exclusive,
        "gridRows": cfg.grid_rows.clamp(1, 10),
        "gridCols": cfg.grid_cols.clamp(1, 10),
        "gridCellW": cfg.grid_cell_w.clamp(40, 260),
        "gridCellH": cfg.grid_cell_h.clamp(40, 200),
        "gridItems": cfg.grid_list,
        // 横条的按应用专项（设置页「按应用绑定」用它列出/编辑）
        "barAppItems": cfg.bar_app_items.iter().map(|b| json!({
            "app": b.app, "items": b.items,
        })).collect::<Vec<_>>(),
        // 多页：设置页要用（页列表 / 按应用切换 / 内容列表跟随当前页）
        "gridPages": cfg.grid_pages.iter().map(|p| json!({
            "id": p.id, "name": p.name, "items": p.items,
        })).collect::<Vec<_>>(),
        "gridDefaultPage": cfg.grid_default_page,
        "gridAppPages": cfg.grid_app_pages.iter().map(|b| json!({
            "app": b.app, "page": b.page,
        })).collect::<Vec<_>>(),
        "gridGap": cfg.grid_gap.clamp(0, 24),
        "gridRadius": cfg.grid_radius.clamp(0, 24),
        "gridShowLabel": cfg.grid_show_label,
        // v2.7.0：单项显示样式覆盖（icon / text / both），没写的项跟着上面那个走
        "gridItemStyle": cfg.grid_item_style,
        "gridEnable": cfg.grid_enable,
        "gridClick": cfg.grid_click,
        "gridAllowAdd": cfg.grid_allow_add,
        "autoStart": cfg.auto_start,
        /* v2.23.117：开机自启的**真实状态**（注册表指向谁 / 有没有计划任务 /
         * 有没有在任务管理器里被禁用）。只读缓存，不现查 —— 配置广播是热路径，
         * 不能每次广播都去跑一遍 `schtasks`。现查走命令 `autostart_state`。 */
        "autoStartState": crate::autostart::ui_state(),
        /* v2.23.24：发**真实生效**的提权状态，别再让开关骗人。
     * 便携测试版恒定 false（它不主动提权），用户明确拨过的按标记文件走。 */
    "autoElevate": crate::read_local_elevate_pref().unwrap_or(!crate::QS_LITE_PORTABLE && cfg.auto_elevate),
        // 智能直达：整条列表原样给前端（含 id / kind / name / note / icon / target）。
        // 横条靠 `@go:<id>` 哨兵来认它，所以 id 必须一起出去。
        "shortcuts": cfg.shortcuts.iter().map(|x| json!({
            "id": x.id,
            "kind": x.kind,
            "target": x.target,
            "name": x.name,
            "note": x.note,
            "icon": x.icon,
            // 默认图标类型（url / app / folder / image / video / audio / text /
            // pdf / archive / code / doc / file）。用户没自定义图标时前端按它挑图，
            // 见 go_icon_kind 的注释：类型跟着目标实时算，不进配置。
            "iconKind": crate::shortcuts::go_icon_kind(&x.kind, &x.target),
        })).collect::<Vec<_>>(),
        // r80：AI 抠图总开关。**模型选择不进这里** —— 它要走 ai_matting_status
        //      命令才知道"文件在不在、运行时能不能加载"，纯配置项表达不了。
        "aiMattingEnable": cfg.ai_matting_enable,
        // r80g：模型目录（空 = 默认位置）。设置页据此显示"已自定义/默认"
        "aiModelDir": cfg.ai_model_dir,
        "iconSize": cfg.icon_size,
        "alpha": cfg.alpha,
        // 待机（鼠标没悬停）时的横条不透明度。设成 100 就等于关掉这套行为。
        "barDimAlpha": cfg.bar_dim_alpha,
        // 渐隐延迟（毫秒）：弹出后先不透明，过了它才淡到 barDimAlpha。
        "barDimDelayMs": cfg.bar_dim_delay_ms,
        /* v2.23.131：这里原本有 `barGlass*`（9 个）和 `barBlur` / `barBgAlpha`
         * 两组键 —— 液态玻璃和磨砂两套外观已从产品里摘掉，字段和下发一起删了。
         * 前端 `bar.js` 只认「横条不透明度 + 主题底色」这一套。 */
        "iconStyle": cfg.icon_style,
        "unifyIcons": cfg.unify_icons,
        "barPadding": cfg.bar_padding,
        "itemRadius": cfg.item_radius,
        "theme": cfg.theme,
        "animations": cfg.animations,
        "shadow": cfg.shadow,
        "anchorAtMouse": cfg.anchor_at_mouse,
        // v1.5.4：横条弹出位置（"above" = 文字上方 / "below" = 下方）。
        // 贴鼠标弹（anchorAtMouse / Ctrl+C 触发）时本项无效。
        "barPos": cfg.bar_pos,
        "delayMs": cfg.delay_ms,
        // 2026-10-23：横条自己收起来的两条阈值（见 config.rs 对应字段的注释）。
        "barIdleSec": cfg.bar_idle_sec,
        "barAwayPx": cfg.bar_away_px,
        // 没取到文字就不弹（默认开）—— 误触乱弹的主要来源。
        "barNeedText": cfg.bar_need_text,
        // v2.16.0：框选之后先停一下（可拖角微调 + 换用途）。关掉 = 松手立即执行。
        "regionAdjust": cfg.region_adjust,
        // v2.18.1：上次在动作条上点的动作 —— 页面拿它当"双击执行"的默认项
        "regionLastAction": cfg.region_last_action,
        // v2.14.0：横条触发方式（"always" = 选中即弹 / "ctrl" = 按住 Ctrl 才弹）。
        // 两者互斥，值只有这两个。
        "barTriggerMode": cfg.bar_trigger_mode,
        "filterMode": cfg.filter_mode,
        "filterList": cfg.filter_list,
        "ocrEnable": cfg.ocr_enable,
        "ocrKey": cfg.ocr_key,
        "ocrSecret": cfg.ocr_secret,
        "ocrLang": cfg.ocr_lang,
        "ocrAccurate": cfg.ocr_accurate,
        "ocrEngine": cfg.ocr_engine,
        // 每家引擎的凭据（需求 2）：设置页据此渲染"当前引擎要填哪几样 + 已填了什么"。
        // 百度那两家老字段（ocrKey/ocrSecret）已并进来，界面不会显示成"没填"。
        "ocrCreds": ocr_creds_view(cfg),
        // r47：「同时识别」名单 —— 默认引擎之外的、要一起跑的那几家。
        // 结果窗的版式（单框 / 多框 + 底部档位）由它 + ocrEngine 派生的
        // **参与名单**决定，所以这里必须发（老代码发的是 ocrParallel）。
        "ocrMulti": cfg.ocr_multi,
        // r49：结果窗是否**固定在默认引擎**那一档（默认开）。前端 ocr.html 的
        // pickDefaultMode 读它决定"谁先出字就先显示谁"还是"一直等默认引擎"。
        "ocrStayDefault": cfg.ocr_stay_default,
        // ⚠ ocrParallel 只留作**向下兼容**（老版本读它）：r47 起它是废弃字段，
        //   sanitize 里会在迁移后把它落回 false。前端已不再使用它。
        "ocrParallel": cfg.ocr_parallel,
        // OCR 文本整理的默认开关（需求 7）。跟着备份走：这是用户偏好，不是
        // 逐机器的东西（对比下面 ocrWinW/H 那段说明）。
        "ocrCleanGarbage": cfg.ocr_clean_garbage,
        "ocrCleanSpace": cfg.ocr_clean_space,
        "ocrCleanWidth": cfg.ocr_clean_width,
        "ocrCleanUnwrap": cfg.ocr_clean_unwrap,
        // ⚠ ocrWinW / ocrWinH **故意不进备份**：OCR 结果窗尺寸是逐机器偏好
        // （4K 台式机上拉好的 1400×1000，同步到小笔记本会开出比屏幕还大的窗）。
        // 用户对备份的要求是「数据」—— 设置、引擎、图标、收藏夹、密钥、
        // WebDAV、排序，这些都在；窗口大小属于「别的」，只在本机 config.json
        // 里持久化。哪天真要跟着备份走，先给 ocr_window_size 加屏幕边界钳制。
        "barList": cfg.bar_list,
        // v2.23.44：这次运行里配置写盘失败的原因（空 = 正常）。
        // 设置页在顶部显示一条红提示 —— 以前只有托盘气泡，错过就不知道了。
        "saveError": config::last_save_error(),
        "favorites": cfg.favorites,
        "favHotkey": cfg.fav_hotkey,
        "backupPassword": cfg.backup_password,
        // 备份目录。以前只写不读（apply_one_setting 收它，config_view 却不发），
        // 于是「导出/云端恢复」之后用户自定义的备份目录**不会跟着回来**，
        // 设置页那一行会悄悄变回「默认」。目录在新机器上不可用也没关系：
        // config::backup_dir_of 会建不出来就退回数据目录（见那里的注释）。
        "backupDir": cfg.backup_dir,
        "favPanelSizes": cfg.fav_panel_sizes,
        // v2.6.9：网格页「添加到这一格」选板的长宽（[宽, 高]，空 = 用默认 560×470）
        "pickSize": cfg.pick_size,
        "sepStyle": cfg.sep_style,
        "customEngines": cfg.custom_engines,
        "apps": cfg.apps,
        "overrideIcons": Value::Object(ov),
        // #138：icons 目录里按引擎名兜底的默认图标（前端插在 overrideIcons
        // 与 iconFile 之间查）
        "dirIcons": Value::Object(di),
        "urlOverrides": Value::Object(uo),
        "aiSuffix": cfg.ai_suffix,
        "aiSuffixes": Value::Object(ais),
        "aiCopyPrompt": cfg.ai_copy_prompt,
        "webdavUrl": cfg.webdav_url,
        "webdavUser": cfg.webdav_user,
        "webdavPass": cfg.webdav_pass,
        "webdavOnStart": cfg.webdav_on_start,
        "webdavOnExit": cfg.webdav_on_exit,
        // v1.2.0：自动更新开关。设置页「关于」里那个勾选框就是它。
        "autoUpdate": cfg.auto_update,
        // v1.5.7：GitHub 个人访问令牌。和 webdavPass 一样是"要回显给本人改"的
        // 凭据 —— 页面是本机文件，config.json 整体加密；但它**不进日志**。
        "githubToken": cfg.github_token,
        // v1.5.16：翻译（多引擎，对齐 OCR 那套）。Key 和 githubToken /
        // webdavPass 一样"回显给本人改"—— 页面是本机文件、config.json 整体加密，
        // 但它**不进日志**。
        "transEnable": cfg.trans_enable,
        // v2.23.80：翻译按钮在不在横条上（用户移出过 = false）。
        // 前端不需要它也能工作（成员资格看 barList），发出来是为了让
        // 「加进横条」那颗按钮的判断和导出/导入口径一致。
        "transAddToBar": cfg.trans_add_to_bar,
        "transEngine": cfg.trans_engine,
        "transMulti": cfg.trans_multi,
        "transCreds": trans_creds_view(cfg),
        "transTarget": cfg.trans_target,
        "lastEngine": cfg.last_engine,
        // r54 识图搜索。跟设置走（是用户偏好，不是逐机器的东西）——
        // 换电脑恢复之后识图引擎的勾选要还在。
        "imgEnable": cfg.img_enable,
        "imgAddToBar": cfg.img_add_to_bar,
        "imgKeepClip": cfg.img_keep_clip,
        "imgDefaultEngine": cfg.img_default_engine,
        // ⚠ 发出之前先归一一遍：老配置里可能存着已下线的引擎 id，
        //   界面拿到直接渲染会出现"选了个不存在的引擎"。
        "imgEngines": crate::imgsearch::normalize_list(&cfg.img_engines),
        "imgPublicUrl": cfg.img_public_url,
        // r76：AI 识图的按键时序 + AI 优先 + 多家自动关按键
        "imgAiPasteDelay": cfg.img_ai_paste_delay,
        "imgAiEnterDelay": cfg.img_ai_enter_delay,
        "imgAiFirst": cfg.img_ai_first,
        "imgAiAutoOffOnMulti": cfg.img_ai_auto_off_on_multi,
        // r56：「最近使用」那一栏。跟着设置走（换电脑恢复之后"最近用过什么"
        // 也还在，用户不会觉得"换了台机器就不认识我了"）。
        // 名单可能很长（每点一次记一笔），展示时按 recentMax 截断在 UI 侧做；
        // 这里发全量，上限由用户选的那档决定。
        "recentEngines": json!(cfg.recent_engines),
        "recentMax": cfg.recent_max,
        // v1.5.13：界面语言（"zh" / "en"）。所有页面都靠它决定要不要走英文，
        // 所以必须随每次广播下发 —— 设置页一改，横条/OCR 窗立刻跟着换。
        "uiLang": config::normalize_ui_lang(&cfg.ui_lang),
        // v1.5.13：启动密码**只报"有没有设"**，绝不把哈希发给前端。
        // 前端据此决定"清除密码"那颗按钮要不要亮。
        "startupPasswordSet": !cfg.startup_password_hash.is_empty(),
    })
}

/* ───────────────────────── v3.0.5：按窗口脱敏 ───────────────────────── */

/// 顶层标量凭据：脱敏后发空串，另附 `<键名>Set` 布尔。
///
/// # v3.0.6：把 `webdavUser` 加进来了
///
/// v3.0.5 的理由是"`webdavUser` 只是用户名，不构成'拿到就能登进去'的凭据"，
/// 这个判断在**纯密码语义**下没错，但漏了一点：WebDAV 用的是 **Basic auth**，
/// 用户名和密码是**成对**构成身份的一等公民 —— 拿到「用户名 + 服务器地址」
/// 就等于拿到账号标识，剩下的攻击面是针对性的钓鱼 / 撞库 / 冒充客服，
/// 而 `webdavUrl` 本来就在配置里明文躺着（它是功能字段，11 个窗口的
/// 「云同步」状态判断要读，抹不得）。
///
/// 也就是说：**单看 `webdavUser` 不是凭据，但「`webdavUser` + 已明文的
/// `webdavUrl`」就是账号标识**。QA 的裁定是收紧，这里照办。
///
/// 回归风险已逐点核过（全部零命中）：
///   · `ui/` 全仓 grep `webdavUser` → 只命中 `ui/settings.html`（输入框定义）
///     和 `ui/settings.js`（`TEXTS` 里的 `['w-webdavUser', 'webdavUser']` 绑定
///     + `refreshWdPreview` 只读 `w-webdavUrl`，**不读 user**）；
///   · `set_setting` / `set_settings` 的全部调用点里没有一处写 `webdavUser`
///     （`settings-card-reset.js` 的 `keysOf` 只收 `^s-` 前缀的 range /
///     checkbox，`w-webdavUser` 是 `w-` 前缀的 text，天然被排除）；
///   · `settings_apply.rs::apply_view`（导入配置）对 `webdavUser` 是
///     **空值不覆盖**（`if !x.trim().is_empty()`），所以即便有窗口把它当空串
///     传回来也不会把真值抹掉；
///   · 导出 / 备份 / 云同步那几条路走的是**裸** `config_view()`（`main.rs:4699`、
///     `export_cmds.rs:60/445`），根本不经过 `mask_credentials`，
///     所以导出的文件里仍然带着真用户名 —— 脱敏只影响 11 个窗口的 JS 上下文。
const CRED_FIELDS: &[&str] = &[
    "ocrKey",
    "ocrSecret",
    "backupPassword",
    "webdavUser",
    "webdavPass",
    "githubToken",
];

/// 按引擎分组的凭据（每家一个 `{key, secret, base, model}`）。
///
/// 脱敏只动 `key` / `secret`：`base` / `model` 不是凭据，而翻译窗的
/// `paneModel()` / `readyHint()` 要靠它们判断"缺模型 / 缺接口地址"，
/// 抹掉会把提示变成瞎报。
const CRED_MAPS: &[&str] = &["ocrCreds", "transCreds"];

/// 只有设置页能拿到明文凭据。
///
/// 依据：`ocrKey` / `ocrSecret` / `ocrCreds` / `backupPassword` / `webdavUser` /
/// `webdavPass` / `githubToken` / `transCreds` 全仓 grep 只命中
///
/// * `ui/settings.html`（输入框定义）
/// * `ui/settings.js`（读写）
/// * `ui/trans.html`（**只读** —— `paneModel` / `readyHint` 拿"填没填"，
///   改成读 `keySet` / `secretSet`，零回写）
///
/// 其余 11 个窗口连读都不读。`set_setting` 的调用点也逐个核过：
/// `bar.js`（`pickSize` / `favPanelSizes`）、`settings-card-reset.js`
/// （`keysOf` 只收 `^s-` 前缀的 range / checkbox）、`trans.html`（`transTarget`）
/// —— **没有任何非 settings 窗口会把空串当"用户清空"写回去**，
/// 这也是这次脱敏唯一的回归风险点。
pub(crate) fn label_wants_credentials(label: &str) -> bool {
    label == "settings"
}

/// 只有横条和设置页需要重字段。
///
/// 依据（逐个调用点核过）：
///
/// * `dirIcons` ← `qsDirIconFor()` ← `bar.js:157` / `settings.js:100,168,7055`
///   / `shared.js:129`（在 `qsAppIconNode` 内）；`qsAppIconNode` 又只被
///   `bar.js` / `settings.js` 调；`bar-panel-lazy.js:388` 也在 index.html 里。
/// * `favorites` ← `qsFavGroups()` / `qsFavFindGroup()` / `qsFavIconNode()` /
///   `qsDisplayName()` —— 调用者同样只有 `bar.js` / `settings.js`。
///
/// `gridpreview.html` 只引 `i18n.js` + `i18n.en.js`，没有 `shared.js`、没有 IPC，
/// 数据全靠父页面 postMessage 递 `it.iconHtml`，零 `CONF` 访问。
pub(crate) fn label_wants_heavy(label: &str) -> bool {
    label == "bar" || label == "settings"
}

/// 把凭据换成空串，并补上 `xxxSet` / `keySet` / `secretSet`。
///
/// ⚠ **不是幂等的**：第二次调用会把已经清空的字段判成"没填"，
/// `xxxSet` 从 `true` 翻成 `false`。所以 `broadcast()` 里必须
/// 「先序列化设置页那份 → 再 mask 一次 → 序列化横条那份 → 再 drop_heavy
/// → 序列化精简那份」，一条线上只走一遍，别重复调。
pub(crate) fn mask_credentials(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    for k in CRED_FIELDS {
        let set = obj
            .get(*k)
            .and_then(|x| x.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        obj.insert((*k).to_string(), Value::String(String::new()));
        obj.insert(format!("{k}Set"), Value::Bool(set));
    }
    for k in CRED_MAPS {
        let Some(Value::Object(m)) = obj.get_mut(*k) else {
            continue;
        };
        for e in m.values_mut() {
            let Some(eo) = e.as_object_mut() else {
                continue;
            };
            let key_set = eo
                .get("key")
                .and_then(|x| x.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            let secret_set = eo
                .get("secret")
                .and_then(|x| x.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            eo.insert("key".to_string(), Value::String(String::new()));
            eo.insert("secret".to_string(), Value::String(String::new()));
            eo.insert("keySet".to_string(), Value::Bool(key_set));
            eo.insert("secretSet".to_string(), Value::Bool(secret_set));
        }
    }
}

/// 摘掉重字段：`dirIcons` 换成空对象、`favorites` 换成空数组。
///
/// ⚠ 保持**类型**不变（`{}` / `[]` 而不是删键）：前端有一堆
/// `Array.isArray(CONF.favorites)` / `CONF.dirIcons && ...` 的判断，
/// 键消失会走到"undefined"分支，改成空容器则一律走"没有"的正常路径。
pub(crate) fn drop_heavy(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    obj.insert("dirIcons".to_string(), Value::Object(Map::new()));
    obj.insert("favorites".to_string(), Value::Array(Vec::new()));
}

/// 按窗口 label 裁剪一份**全量**视图（`get_config` 用）。
///
/// `broadcast()` 不走这里：它要把同一份 `Value` 连续削成三种形状、
/// 每种只序列化一次（见 `main.rs::broadcast` 的注释），所以那里直接调
/// `mask_credentials` / `drop_heavy`。
pub(crate) fn redact_view_for(v: &mut Value, label: &str) {
    if !label_wants_credentials(label) {
        mask_credentials(v);
    }
    if !label_wants_heavy(label) {
        drop_heavy(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造一份"每样凭据都填了"的配置。
    fn cfg_with_creds() -> config::Config {
        let mut c = config::Config::default();
        c.ocr_key = "OCR-KEY-PLAINTEXT".into();
        c.ocr_secret = "OCR-SECRET-PLAINTEXT".into();
        c.backup_password = "BACKUP-PW-PLAINTEXT".into();
        c.webdav_pass = "WEBDAV-PW-PLAINTEXT".into();
        /* v3.0.6：`webdavUser` 也算凭据了（Basic auth 下「用户名 + 明文 URL」
         * 就是账号标识，见 `CRED_FIELDS` 的 doc）。这里造一个**像真账号**的值，
         * 让下面「整份 JSON 里不许出现任何一段明文凭据」那条兜底断言能抓住漏网。 */
        c.webdav_user = "WEBDAV-USER-PLAINTEXT".into();
        c.github_token = "GH-TOKEN-PLAINTEXT".into();
        // 引擎级凭据：挑注册表里真实存在的头两家，免得以后改名把测试带崩。
        let oid = ocr_engines::ENGINES[0].id;
        c.ocr_keys.insert(oid.to_string(), "OCR-ENGINE-KEY".into());
        c.ocr_secrets
            .insert(oid.to_string(), "OCR-ENGINE-SECRET".into());
        c.ocr_bases.insert(oid.to_string(), "https://ocr.example".into());
        c.ocr_models.insert(oid.to_string(), "ocr-model-x".into());
        let tid = trans_engines::ENGINES[0].id;
        c.trans_keys.insert(tid.to_string(), "TRANS-ENGINE-KEY".into());
        c.trans_secrets
            .insert(tid.to_string(), "TRANS-ENGINE-SECRET".into());
        c.trans_bases
            .insert(tid.to_string(), "https://trans.example".into());
        c.trans_models.insert(tid.to_string(), "trans-model-x".into());
        c
    }

    #[test]
    fn 设置窗口拿到明文凭据() {
        let mut v = config_view_of(&cfg_with_creds());
        redact_view_for(&mut v, "settings");
        assert_eq!(v["ocrKey"], json!("OCR-KEY-PLAINTEXT"));
        assert_eq!(v["ocrSecret"], json!("OCR-SECRET-PLAINTEXT"));
        assert_eq!(v["backupPassword"], json!("BACKUP-PW-PLAINTEXT"));
        assert_eq!(v["webdavUser"], json!("WEBDAV-USER-PLAINTEXT"));
        assert_eq!(v["webdavPass"], json!("WEBDAV-PW-PLAINTEXT"));
        assert_eq!(v["githubToken"], json!("GH-TOKEN-PLAINTEXT"));
        let tid = trans_engines::ENGINES[0].id;
        assert_eq!(v["transCreds"][tid]["key"], json!("TRANS-ENGINE-KEY"));
        assert_eq!(v["transCreds"][tid]["secret"], json!("TRANS-ENGINE-SECRET"));
    }

    #[test]
    fn 非设置窗口拿不到明文凭据但知道填没填() {
        let cfg = cfg_with_creds();
        let oid = ocr_engines::ENGINES[0].id;
        let tid = trans_engines::ENGINES[0].id;
        /* 12 个 label 里除 settings 之外的 11 个，一个都不能漏。
         * 这份名单和 main.rs::broadcast 的 CFG_TARGETS 必须一致 ——
         * 以后新加窗口时两边都要看一眼。 */
        for label in [
            "bar", "ocr", "trans", "qr", "qrgen", "iconedit", "lock", "update", "picker", "toast",
            "gridpreview",
        ] {
            let mut v = config_view_of(&cfg);
            redact_view_for(&mut v, label);

            for k in CRED_FIELDS {
                assert_eq!(v[*k], json!(""), "{label} 的 {k} 必须是空串");
                assert_eq!(v[format!("{k}Set")], json!(true), "{label} 的 {k}Set 必须为 true");
            }
            for (map, id) in [("ocrCreds", oid), ("transCreds", tid)] {
                assert_eq!(v[map][id]["key"], json!(""), "{label} 的 {map}.key 必须为空");
                assert_eq!(v[map][id]["secret"], json!(""), "{label} 的 {map}.secret 必须为空");
                assert_eq!(v[map][id]["keySet"], json!(true), "{label} 的 {map}.keySet");
                assert_eq!(
                    v[map][id]["secretSet"],
                    json!(true),
                    "{label} 的 {map}.secretSet"
                );
            }
            /* 脱敏不能误伤非凭据字段：翻译窗的 paneModel / readyHint 要用。 */
            assert_eq!(v["transCreds"][tid]["model"], json!("trans-model-x"));
            assert_eq!(v["transCreds"][tid]["base"], json!("https://trans.example"));
            assert_eq!(v["ocrCreds"][oid]["model"], json!("ocr-model-x"));

            /* 整份 JSON 里不许再出现任何一段明文凭据 —— 逐字段 assert 之外
             * 再兜一层，防止以后有人往视图里加了新凭据字段却忘了进 CRED_FIELDS。 */
            let dump = v.to_string();
            for secret in [
                "OCR-KEY-PLAINTEXT",
                "OCR-SECRET-PLAINTEXT",
                "BACKUP-PW-PLAINTEXT",
                "WEBDAV-USER-PLAINTEXT",
                "WEBDAV-PW-PLAINTEXT",
                "GH-TOKEN-PLAINTEXT",
                "OCR-ENGINE-KEY",
                "OCR-ENGINE-SECRET",
                "TRANS-ENGINE-KEY",
                "TRANS-ENGINE-SECRET",
            ] {
                assert!(!dump.contains(secret), "{label} 的配置里漏出了 {secret}");
            }
        }
    }

    #[test]
    fn 没填的凭据报告为未设置() {
        let mut v = config_view_of(&config::Config::default());
        redact_view_for(&mut v, "ocr");
        for k in CRED_FIELDS {
            assert_eq!(v[format!("{k}Set")], json!(false), "{k}Set 应为 false");
        }
        let tid = trans_engines::ENGINES[0].id;
        assert_eq!(v["transCreds"][tid]["keySet"], json!(false));
        assert_eq!(v["transCreds"][tid]["secretSet"], json!(false));
    }

    #[test]
    fn 重字段只给横条和设置页() {
        let mut c = config::Config::default();
        c.favorites = vec![config::FavGroup {
            id: "g1".into(),
            name: "常用".into(),
            ..Default::default()
        }];
        let base = config_view_of(&c);
        assert!(base["favorites"].as_array().is_some_and(|a| a.len() == 1));

        for label in ["bar", "settings"] {
            let mut v = config_view_of(&c);
            redact_view_for(&mut v, label);
            assert_eq!(v["favorites"].as_array().map(|a| a.len()), Some(1), "{label} 要留收藏");
        }
        for label in [
            "ocr", "trans", "qr", "qrgen", "iconedit", "lock", "update", "picker", "toast",
            "gridpreview",
        ] {
            let mut v = config_view_of(&c);
            redact_view_for(&mut v, label);
            assert_eq!(v["favorites"], json!([]), "{label} 不该拿到收藏");
            assert_eq!(v["dirIcons"], json!({}), "{label} 不该拿到 dirIcons");
            /* 键必须还在（只是空的）：前端一堆 `Array.isArray(CONF.favorites)`
             * 和 `CONF.dirIcons && ...`，删键会走到 undefined 分支。 */
            assert!(v.get("favorites").is_some());
            assert!(v.get("dirIcons").is_some());
        }
    }
}

