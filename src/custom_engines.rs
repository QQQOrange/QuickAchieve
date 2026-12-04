//! 横条分隔线（哨兵）+ 用户自定义搜索引擎的增删改与校验。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`broadcast`, `st`

use super::*;

/* ---------------------- 横条上的「分隔线」 ---------------------- */
/*
 * 分隔线不是独立的配置项，而是 bar_list 里的一个哨兵元素 —— 这样存档格式
 * 一个字都不用改，老配置照读，而且「排序」这件事天然就复用了同一套逻辑。
 * 引擎名不可能正好是一个竖线，当哨兵是安全的。
 */

/// 追加一条分隔线到横条末尾。
///
/// 只追加不插队：想放别的位置就在设置里拖一下。这样后端只有一条最简单的
/// 路径，不用再定义一个「插到第几个」的参数。
#[crate::t::command]
fn add_separator() {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        if cfg.bar_list.len() >= 64 {
            return;
        }
        cfg.bar_list.push(config::SEP.to_string());
        config::save_deferred(&cfg);
    }
    broadcast();
}

/// 删掉第 `index` 条分隔线。
///
/// 按**下标**删而不是按名字删：分隔线可以有好几条、名字全都一样，
/// 按名字删永远只能删掉第一条，用户点第二条会「没反应」。
#[crate::t::command]
fn remove_separator(index: usize) {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        if index >= cfg.bar_list.len() || cfg.bar_list[index] != config::SEP {
            return;
        }
        cfg.bar_list.remove(index);
        config::save_deferred(&cfg);
    }
    broadcast();
}

/// 把第 `from` 项挪到第 `to` 个位置。拖拽排序和 ↑↓ 微调都走这里。
///
/// 全程用下标，一次名字都不碰 —— 分隔线名字重复，按名字定位必然张冠李戴。
/// 语义是「挪完之后它待在第 `to` 位」，所以先摘出来再插进去，两边都自洽。
#[crate::t::command]
fn move_bar_item(from: usize, to: usize) {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        let n = cfg.bar_list.len();
        if n == 0 || from >= n {
            return;
        }
        let to = to.min(n - 1);
        if from == to {
            return;
        }
        let item = cfg.bar_list.remove(from);
        cfg.bar_list.insert(to, item);
        config::save_deferred(&cfg);
    }
    broadcast();
}

/* ---------------------- 用户自定义搜索引擎 ---------------------- */

/// 校验并规整一个自定义引擎。
///
/// 单独抽出来是因为「新增」和「编辑」要走**完全相同**的一套规则 —— 否则很容易
/// 出现「新增时不让重名、改名却能改成重名」这种半拉子校验。
/// `skip` 是编辑时自己的下标：检查重名要跳过自己，不然改个分类都保存不了。
/// `kind` 是三类里的哪类：搜索类的地址必须带 `%s`；打开类恰恰相反 —— 它是
/// 原样打开的，留个 `%s` 反而会在浏览器地址里露出一个没人替换的占位符；
/// 快捷键类的地址没有意义（点了不打开页面），要校验的是 `hotkey` 按键序列。
// 「新增」和「编辑」共用这一套校验，参数与两个命令的入参一一对应。
// 收拢成结构体反而要在两个调用点各拆一次包，得不偿失。
#[allow(clippy::too_many_arguments)]
pub(crate) fn clean_custom_engine(
    cfg: &config::Config,
    name: &str,
    url: &str,
    category: &str,
    kind: config::EngineKind,
    hotkey: &str,
    /* r58：快捷键引擎的「绑定应用」三件套。
     * ⚠ 非快捷键类一律存空/关（下面会强制），免得用户把一类引擎改成另一类之后
     *   旧设置以意想不到的方式活过来。
     * r76 加第四件 `app_launch_delay`：拉起来之后、发键之前额外等多久。 */
    bind_app: bool,
    app_path: &str,
    app_admin: bool,
    app_launch_delay: u32,
    // r90：触发时要不要把目标应用的主窗口调到前台（只对快捷键类有意义）。
    app_bring_front: bool,
    skip: Option<usize>,
) -> Result<config::CustomEngine, String> {
    let name = name.trim();
    let url = url.trim();
    let category = category.trim();
    let hotkey = hotkey.trim();
    let app_path = app_path.trim();

    if name.is_empty() {
        return Err("名字不能为空".into());
    }
    if name.chars().count() > 24 {
        return Err("名字太长了，控制在 24 个字以内".into());
    }
    if name.contains(config::SEP) {
        return Err("名字里不能有竖线「|」，它被用作分隔线的标记".into());
    }
    /* 同理：`@ocr` / `@any` … 都是横条上那几颗功能按钮在 bar_list 里的哨兵。
     * 不挡的话，用户建一个同名引擎就能顶掉那颗按钮（渲染时哨兵分支先命中，
     * 他自己的那条永远点不出来）。v2.23.4 起按 `config::reserved_sentinel_name`
     * 的整张表挡，不再只挡 @ocr。 */
    if let Some(who) = config::reserved_sentinel_name(name) {
        return Err(format!("名字不能是「{name}」，它是{who}"));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("名字里不能有换行之类的控制字符".into());
    }
    // 和内置引擎重名会让「这一排到底点开哪个」变得无法解释，直接拒绝
    if engines::engines().contains_key(name) {
        return Err(format!("「{name}」和内置引擎重名了，换个名字吧"));
    }
    // 和别的自定义引擎重名同样不行
    for (i, e) in cfg.custom_engines.iter().enumerate() {
        if Some(i) == skip {
            continue;
        }
        if e.name == name {
            return Err(format!("已经有一个叫「{name}」的自定义引擎了"));
        }
    }

    // URL 检查按种类分岔：快捷键类压根不用地址（点了不打开页面），
    // 它的替代品是按键序列；另两类的老规则一样严格。
    if kind == config::EngineKind::Hotkey {
        if hotkey.is_empty() {
            return Err("快捷键类要填按键序列，例如 ctrl+shift+t".into());
        }
        // 保存时就解析一遍：拼错（比如 ctrl++c、只有一个修饰键）当场报错，
        // 而不是等用户点了图标才发现"没反应"。
        if win::parse_hotkey(hotkey).is_none() {
            return Err("按键序列看不懂。写法像这样：ctrl+shift+t / alt+tab / f5 / win+d".into());
        }
        /* r58：开了「绑定应用」就必须真的选一个应用。
         *
         * 不挡的话，用户勾了开关却没选应用 → 点图标时 `bind_app=true` 但路径空，
         * 代码会跳过整套逻辑、直接发键 —— 用户以为"我明明绑了应用"，
         * 实际上什么都没绑。保存时当场说清楚比事后猜好。 */
        if bind_app {
            if app_path.is_empty() {
                return Err(
                    "勾了「先确保应用在运行」就要选一个应用（点旁边的「选择…」）".into(),
                );
            }
            if !std::path::Path::new(app_path).exists() {
                return Err(format!("找不到这个应用：{app_path}"));
            }
            if win::exe_name_of(app_path).is_empty() {
                return Err("应用路径看不懂，请重新选一次".into());
            }
        }
    } else {
        if url.is_empty() {
            return Err("地址不能为空".into());
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err("地址要以 http:// 或 https:// 开头".into());
        }
        match kind {
            config::EngineKind::Search => {
                if !url.contains("%s") {
                    return Err("搜索地址里要用 %s 标出关键词的位置，例如：\nhttps://example.com/search?q=%s".into());
                }
            }
            config::EngineKind::Open => {
                if url.contains("%s") {
                    return Err("打开类地址是原样打开的，不能有 %s；想带关键词搜索请选「搜索」类".into());
                }
            }
            /* ⚠ 用 `Err` 而不是 `unreachable!`。
             *
             * 内层确实已经在外面的 `if kind == Hotkey` 分流过了，但
             * `EngineKind` 是可扩展枚举 —— 将来加一个变体忘了改这里，
             * `unreachable!` 会**直接 panic 把程序带走**，而用户只是在校验
             * 一个自定义引擎。返回一条错误最多是"这个引擎没存上"。 */
            config::EngineKind::Hotkey => {
                return Err("快捷键类引擎在上面已经分流了，走到这里说明内部状态异常".into());
            }
        }
        if url.chars().any(|c| c.is_whitespace()) {
            return Err("地址里不能有空格（空格请写成 %20）".into());
        }
    }

    Ok(config::CustomEngine {
        name: name.to_string(),
        // 快捷键类的 url 一律存空串：它的调用信息全在 hotkey 字段里，
        // 存个用不到的值只会让以后读代码的人犯迷糊。
        url: if kind == config::EngineKind::Hotkey {
            String::new()
        } else {
            url.to_string()
        },
        category: if category.is_empty() {
            config::DEFAULT_CUSTOM_CATEGORY.to_string()
        } else {
            category.to_string()
        },
        kind,
        hotkey: if kind == config::EngineKind::Hotkey {
            hotkey.to_string()
        } else {
            String::new()
        },
        // r58：三件套只对快捷键类有效，其余类一律落成"关/空"
        bind_app: kind == config::EngineKind::Hotkey && bind_app,
        app_path: if kind == config::EngineKind::Hotkey {
            app_path.to_string()
        } else {
            String::new()
        },
        // r58：三件套只对快捷键类有效，其余类一律落成"关/空"；
        // r76：第四件 `app_launch_delay` 同理，且钳在 0..=60000（60 秒）——
        // 用户手打一个 999999 会把横条卡死一分钟，那是能把软件弄成"假死"的输入。
        app_admin: kind == config::EngineKind::Hotkey && app_admin,
        app_launch_delay: if kind == config::EngineKind::Hotkey {
            app_launch_delay.min(60_000)
        } else {
            0
        },
        // r90：同上 —— 只对快捷键类有效，其余类强制 false
        app_bring_front: kind == config::EngineKind::Hotkey && app_bring_front,
        })
}

#[crate::t::command]
// Tauri 命令参数必须平铺（前端 invoke 按名字传），无法收拢成结构体。
#[allow(clippy::too_many_arguments)]
fn add_custom_engine(
    name: String,
    url: String,
    category: String,
    kind: String,
    hotkey: String,
    /* r58：绑定应用三件套。用 Option 是为了**向后兼容** —— 前端还没升级时
     * 不传这些键，命令照样能跑（等价于"没绑应用"），不会因为缺参数报错。
     * r76 加第四件 app_launch_delay，同理（不传 = 用默认 900ms）。 */
    bind_app: Option<bool>,
    app_path: Option<String>,
    app_admin: Option<bool>,
    app_launch_delay: Option<u32>,
    // r90：触发这个快捷键时要不要把目标应用的主窗口调到前台。
    // 用 Option 向后兼容（不传 = 默认 false，即"不动它的窗口"）。
    app_bring_front: Option<bool>,
) -> Result<(), String> {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("内部状态异常".into()),
        };
        if cfg.custom_engines.len() >= 60 {
            return Err("自定义引擎最多 60 个".into());
        }
        let kind = config::EngineKind::parse(&kind);
        let e = clean_custom_engine(
            &cfg,
            &name,
            &url,
            &category,
            kind,
            &hotkey,
            bind_app.unwrap_or(false),
            app_path.as_deref().unwrap_or(""),
            app_admin.unwrap_or(false),
            app_launch_delay.unwrap_or(config::default_app_launch_delay()),
            app_bring_front.unwrap_or(false),
            None,
        )?;
        let name_for_bar = e.name.clone();
        cfg.custom_engines.push(e);
        /* r89：新加的自定义引擎**顺手放进横条末尾**。
         *
         * 用户报的那个 bug 里有一半是这个：他"把一个快捷键引擎加入到了横条"，
         * 但引擎库里找不到 —— 说明"加进横条"和"引擎存在"这两件事在他那里
         * 脱节了。默认帮他放进去，用户想移出随时在「横条上的引擎」里点一下
         * 就行（移出只删哨兵、不删引擎本身）。
         *
         * ⚠ 只在**还没在里面**时追加，避免重复条目。 */
        if !cfg.bar_list.iter().any(|n| n == &name_for_bar) {
            cfg.bar_list.push(name_for_bar);
        }
        config::save_deferred(&cfg);
    }
    broadcast();
    Ok(())
}

#[crate::t::command]
// 同 add_custom_engine：Tauri 命令参数必须平铺。
#[allow(clippy::too_many_arguments)]
fn update_custom_engine(
    index: usize,
    name: String,
    url: String,
    category: String,
    kind: String,
    hotkey: String,
    bind_app: Option<bool>,
    app_path: Option<String>,
    app_admin: Option<bool>,
    app_launch_delay: Option<u32>,
    // r90：触发时要不要把目标应用的主窗口调到前台。
    app_bring_front: Option<bool>,
) -> Result<(), String> {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("内部状态异常".into()),
        };
        if index >= cfg.custom_engines.len() {
            return Err("这个引擎已经不在了".into());
        }
        let kind = config::EngineKind::parse(&kind);
        let e = clean_custom_engine(
            &cfg,
            &name,
            &url,
            &category,
            kind,
            &hotkey,
            bind_app.unwrap_or(false),
            app_path.as_deref().unwrap_or(""),
            app_admin.unwrap_or(false),
            app_launch_delay.unwrap_or(config::default_app_launch_delay()),
            app_bring_front.unwrap_or(false),
            Some(index),
        )?;
        let old = cfg.custom_engines[index].name.clone();
        let new = e.name.clone();
        cfg.custom_engines[index] = e;

        // 改了名字就把引用它名字的地方一起改过去，否则横条上那一格会凭空消失
        if old != new {
            for n in cfg.bar_list.iter_mut() {
                if *n == old {
                    *n = new.clone();
                }
            }
            if let Some(u) = cfg.url_overrides.remove(&old) {
                cfg.url_overrides.insert(new.clone(), u);
            }
            if let Some(s) = cfg.ai_suffixes.remove(&old) {
                cfg.ai_suffixes.insert(new.clone(), s);
            }
            if let Some(f) = cfg.overrides.remove(&old) {
                cfg.overrides.insert(new, f);
            }
        }
        config::save_deferred(&cfg);
    }
    broadcast();
    Ok(())
}

#[crate::t::command]
fn remove_custom_engine(index: usize) {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return,
        };
        if index >= cfg.custom_engines.len() {
            return;
        }
        let e = cfg.custom_engines.remove(index);
        // 顺手把它的痕迹清干净：横条、URL 改写、专属后缀、自定义图标。
        // 留着不管的话，横条上会多出一格「点不动的幽灵图标」。
        cfg.bar_list.retain(|n| n != &e.name);
        cfg.url_overrides.remove(&e.name);
        cfg.ai_suffixes.remove(&e.name);
        if let Some(f) = cfg.overrides.remove(&e.name) {
            config::drop_icon(&f);
        }
        config::save_deferred(&cfg);
    }
    broadcast();
}

