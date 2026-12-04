//! 收藏夹导入导出 + 配置导入导出（含加密、风险确认、取消）。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`APP`, `MAX_BACKUP_BYTES`, `app`, `broadcast`, `cfg_with`, `config_view`, `st`

use super::*;

/// r54 需求 3：把可勾选的导出项清单发给设置页。
///
/// 和 `img_engines_list` / `ocr_engines_list` 一个路子：**界面驱动自数据**。
/// 勾选界面、隐私标记、默认勾选状态全由 `export::GROUPS` 一张表定 ——
/// 加一项导出内容只改那一处，设置页自动跟上，不会出现"后端支持、界面没有"。
#[crate::t::command]
fn export_groups_list() -> Value {
    export::items()
}

/// r54 需求 3：**明文**配置导出（按用户勾选的项）。
///
/// 与 `export_config`（备份）的区别，用户原话已经说清了：
/// 「导出的配置数据不加密，可直接被他人导入恢复；备份功能单独存在且支持加密」。
/// 所以这里：
///   * **不加密**（备份那边按备份密码 AES-GCM，这边一个字都不碰）；
///   * 文件名后缀用 `.qsconf`（明文导出）而不是 `.QuickAchieve`（备份）——
///     资源管理器里就能看出哪份是能直接给人家的明文，哪份是加密备份；
///   * 内容是 `{kind, items, at, data}`，`data` 只含勾中组的键。
///
/// ⚠ 这条命令只是"弹对话框 + 把选中的路径交给 `export::write_plain`"的**薄壳**。
///   真正的活儿在那个纯函数里（可单测、不碰 GUI）—— 拆开是刻意的：真机探针
///   没法在新式 IFileDialog 里输路径（文件名框默认没有键盘焦点，注入的按键
///   全被对话框吃掉，实测白跑三轮），而"导出的文件能不能再导回来"这条链路
///   必须验。拆出来之后单测覆盖来回逻辑，真机探针只验界面/对话框本身。
#[crate::t::command]
fn export_items(app: AppHandle, items: Vec<String>, encrypt: Option<bool>) {
    win::log(&format!("export_items: {items:?} encrypt={encrypt:?}"));
    let encrypt = encrypt.unwrap_or(false);
    if items.is_empty() {
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", "一项都没勾，没什么可导出的".to_string()));
        return;
    }
    let _ = app.run_on_main_thread(move || {
        let mut dlg = rfd::FileDialog::new()
            .set_title("导出 Quick Achieve 配置（明文）")
            .set_file_name(format!("config({}).qsconf", config::backup_stamp()))
            .add_filter("QuickAchieve 明文配置", &["qsconf"])
            .add_filter("JSON", &["json"]);
        let bdir = cfg_with(config::backup_dir_of);
        if bdir.is_dir() {
            dlg = dlg.set_directory(bdir);
        }
        let Some(p) = picked_file(dlg) else {
            win::log("export_items: cancelled");
            return;
        };
        /* 这份导出最后到底是密文还是明文 —— 必须**先算出来**才能写对 toast。
         * 判据和 `write_plain` 内部完全一致（同一个 `needs_encrypt`），
         * 不会出现"说是明文、其实是密文"这种自相矛盾的回执。 */
        let view = config_view();
        let forced = {
            let (_, data) = export::build(&view, &items);
            export::needs_encrypt(&items, &data)
        };
        let sealed = forced || encrypt;
        let msg = match export::write_plain(
            &p,
            &items,
            &view,
            // 用本机备份密码加密；导出时不会明文保存它
            Some(&cfg_with(|c| c.backup_password.clone())),
            encrypt,
        ) {
            Ok(n) => {
                win::log(&format!(
                    "export_items -> {} keys={n} sealed={sealed} forced={forced}",
                    p.display()
                ));
                /* 回执必须说清三件事之一：强制加密 / 自选加密 / 明文。
                 * 用户可能正要把文件发给别人，含糊一句就会误导。 */
                if forced {
                    format!(
                        "配置已导出（{n} 个设置项）—— 含隐私项，已强制加密；\
                         对方要在「备份」页填上同一个备份密码才能导入"
                    )
                } else if sealed {
                    format!(
                        "配置已导出并加密（{n} 个设置项）—— 导入时需要输入这次用的备份密码"
                    )
                } else {
                    format!("配置已导出（明文，{n} 个设置项，可直接发给别人导入）")
                }
            }
            Err(e) => {
                win::log(&format!("export_items failed: {e}"));
                // 这里的 e 是有话要说的（比如"有隐私项必须设密码"），别吞掉
                e
            }
        };
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", msg));
    });
}

/// `rfd::FileDialog::save_file()` 的小包装：只为了让调用处少一层 Option 嵌套。
fn picked_file(dlg: rfd::FileDialog) -> Option<std::path::PathBuf> {
    dlg.save_file()
}

/// 已选好、等着用户输密码的那份导入文件。
///
/// 为什么要有这个全局：原生文件对话框只能弹一次，而"这份文件是加密的、要密码"
/// 是**选完之后**才知道的事。把路径存下来，等前端把密码送回来就行 ——
/// 否则得让用户重新选一遍文件，还得先跟他解释为什么。
static IMPORT_PENDING: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// 导入前的一次原生确认（`rfd::MessageDialog`）。返回 `true` = 用户选了「是」。
///
/// # 为什么要有这一步（v3.0.1）
///
/// 一份 `.qsconf` 勾了 `apps` / `secrets` 组之后，能往本机塞**外部软件的启动项**
/// 和**密钥**。这两样一旦被一份来路不明的文件改掉：
///   · 「外部软件」会出现在横条上，用户点一下就是执行文件里指定的程序；
///   · 「密钥」换了之后，所有网盘 / GitHub 请求都走对方的账号。
/// 所以在这条路上补一次"你确定吗"，并且要求用户**看见分组名**再决定。
///
/// ⚠ 对话框必须回主线程开：`rfd` 在后台线程弹窗时 DWM 会给前台窗口做 Ghost
///   替身，表现是整个界面没反应（见 `pick_app` 上面那段注释）。
///   `import_apply` 目前都在主线程被调，`run_on_main_thread` 在主线程上是当场
///   内联执行的，`recv` 只是把结果取回来；将来若有人从工作线程调也照样能工作。
fn confirm_import_risky(groups: &[&str]) -> bool {
    let body = format!(
        "本次导入会覆盖这些分组：{}\n\n\
         ⚠ 其中包含「外部软件 / 密钥」，只应从可信来源导入。\n\
         外部软件的启动参数与管理员身份不会被导入（需要你自己再配一遍）。\n\n\
         确定继续导入吗？",
        groups.join("、")
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let show = move || {
        let r = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("导入配置")
            .set_description(&body)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        let _ = tx.send(matches!(r, rfd::MessageDialogResult::Yes));
    };
    let Some(app) = APP.get() else {
        /* 没有窗口 = 没有用户可以问。**宁可不导入**：这一步的整个意义就是
         * "让用户看着分组名点头"，问不到就不该替他决定。 */
        win::log("import: 没有窗口，无法弹确认框，已放弃导入");
        return false;
    };
    if app.run_on_main_thread(show).is_err() {
        win::log("import: 确认框投递主线程失败，已放弃导入");
        return false;
    }
    // 300 秒和 pick_app 同口径：用户可能停下来读这几行字
    rx.recv_timeout(std::time::Duration::from_secs(300))
        .unwrap_or(false)
}

/// 把读出来的那份数据灌进配置（明文 / 解密之后共用这一段）。
///
/// ⚠ **合并式**而不是覆盖式：只把文件里带的那些键灌回去，别的键原样留着。
///   这正是"我只导出搜索引擎配置给同事"能用的前提 —— 要是整份覆盖，
///   同事的收藏夹、快捷键会被我这份文件清空。
fn import_apply(items: Vec<String>, data: Value) -> Result<(), String> {
    // v2.23.20：导入也是整份写配置，和云同步互斥（理由见 restore_backup_file）
    let Some(_guard) = SyncGuard::acquire() else {
        return Err("正在和云端同步，稍等一下再导入".into());
    };
    let n_keys = data.as_object().map(|o| o.len()).unwrap_or(0);
    let named: Vec<&str> = items
        .iter()
        .filter_map(|id| export::find_group(id).map(|g| g.name))
        .collect();
    /* v3.0.1：**高风险分组要先征得同意**。
     *
     * 位置很讲究：必须在灌键之前、而且**不能端着配置锁**（`st().cfg.lock()`）
     * 弹窗 —— 用户盯着对话框的那几十秒里，主线程上别的命令也得能读配置。
     *
     * 哪三组算"高风险"（判据是"这份文件能替用户做的、他事后看不出来的事"）：
     *   · `apps`  —— 往横条上加一格"外部软件"，点一下就是执行文件里写的程序；
     *   · `secrets` —— GitHub 个人访问令牌，换了之后所有请求都走对方账号；
     *   · `backupSettings` —— WebDAV 地址 + 账号 + 密码 + 备份密码。它比前两组更阴：
     *     把 WebDAV 指到攻击者的服务器，之后每次同步都是**主动把配置送出去**，
     *     而界面上的地址看起来仍然是一个正常的 https 链接。
     *     （这条是比任务单上"apps / secrets"多出来的一项，理由就是上面这行。） */
    let risky: Vec<&str> = ["apps", "secrets", "backupSettings"]
        .iter()
        .filter(|id| items.iter().any(|x| x == **id))
        .filter_map(|id| export::find_group(id).map(|g| g.name))
        .collect();
    if !risky.is_empty() && !confirm_import_risky(&risky) {
        win::log("import_items: 用户在确认框上取消（含外部软件/密钥）");
        return Err("已取消导入".to_string());
    }
    /* 令牌有没有被这份文件换掉 —— 必须在灌键**之前**记下来。
     *
     * 为什么要专门说一句：一份别人给的 `.qsconf` 只要勾了 secrets 组，
     * 就能把本机令牌换成对方的。换了之后你所有 GitHub 请求都走对方账号，
     * 对方能看到你查了哪些仓库。这不是阻止（用户可能就是想换），
     * 但**绝不能一声不响**。 */
    let token_before = cfg_with(|c| c.github_token.trim().to_string());
    let mut token_note = String::new();
    {
        let mut cfg = st()
            .cfg
            .lock()
            .map_err(|_| "配置正忙，稍后再试".to_string())?;
        // 灌键。⚠ 这里复用 apply_view 而不是自己写一套读取规则：
        //   clamp、默认值、归一化（比如 imgEngines 过 normalize_list）、
        //   **图标落盘**（overrideIcons 里的 dataURL 由 config::restore_icon
        //   写回 icons 目录并回填 overrides）全都和备份恢复走同一条路。
        //   两条导入路用同一套解析，是"导入结果可预期"的前提 —— 自己再写
        //   一份的话，同一个键在备份恢复和明文导入里会读出两种结果。
        settings_apply::apply_view(&data, &mut cfg);
        /* v3.0.1：**外来文件里的外部软件要再过一遍清洗**（见
         * `settings_apply::sanitize_imported_apps` 的注释）。
         *
         * 为什么放在这里而不是 `apply_view` 里：那个函数也被「恢复备份 / 云端同步」
         * 用着，而那两条搬的是**用户自己的**配置 —— 用户给欧路词典配的
         * `-w {query}` 和「以管理员运行」必须原样回来。只有"导入一份别人给的文件"
         * 这条路上的 args/admin 才是不可信的（文件里写 `args:"/c 任意命令"` +
         * `admin:true`，用户点一下横条就等于用 UAC 跑了它指定的命令）。
         *
         * 地址同样要校验：`javascript:` 之类协议进了 url，点一下就是执行脚本。 */
        {
            let apps = std::mem::take(&mut cfg.apps);
            let (clean, dropped) = settings_apply::sanitize_imported_apps(apps);
            if dropped > 0 {
                win::log(&format!(
                    "import_items: 外部软件里有 {dropped} 条地址不合法，已跳过"
                ));
            }
            cfg.apps = clean;
            /* id 被重发之后，`bar_list` 里那条旧的 `@app:<旧id>` 成了悬空哨兵 ——
             * 再剪一次，别让横条上留一格点了没反应的死格子。 */
            let pruned = config::prune_dangling_app_sentinels(&mut cfg);
            if pruned > 0 {
                win::log(&format!(
                    "import_items: 剪掉 {pruned} 个指向被丢弃/换 id 外部软件的横条哨兵"
                ));
            }
        }
        let after = cfg.github_token.trim().to_string();
        if !after.is_empty() && after != token_before {
            win::log("import_items: 个人访问令牌被文件里的值替换");
            token_note = if token_before.is_empty() {
                "，并已填入文件里的个人访问令牌".to_string()
            } else {
                "；个人访问令牌已被文件里的值替换".to_string()
            };
        }
        config::save_deferred(&cfg);
    }
    broadcast();
    win::log(&format!(
        "import_items done: {n_keys} keys, groups={named:?}"
    ));
    let _ = APP.get().map(|a| {
        a.emit_to(
            "settings",
            "qs://toast",
            format!(
                "已导入 {} 项（{} 个设置项）{token_note}",
                named.len(),
                n_keys
            ),
        )
    });
    Ok(())
}

/// 读一份导出文件并导入。`password` 只对密码信封有意义。
fn import_open(p: &std::path::Path, password: Option<&str>) -> Result<(), String> {
    let (items, data) = export::read_plain(p, MAX_BACKUP_BYTES, password)?;
    import_apply(items, data)
}

/// r54 需求 3：导入导出的配置（第一步：选文件）。
///
/// # v1.5.10：加密的导出要用户**自己输密码**
///
/// 以前这里是"悄悄用本机备份密码去解"。问题在于：一份从别的机器导出、
/// 用另一个密码加密的文件，用户会收到一句"密码不对"，而界面上没有任何
/// 让他输密码的地方 —— 他只能去「备份」页改密码，那会连累所有其他备份。
///
/// 现在分三步：
///   1. 选文件（这里）；
///   2. 是**密码信封**就发 `qs://import-need-password`，前端弹输入框；
///   3. 前端把密码送回来调 [`import_with_password`]。
///
/// 明文和 DPAPI 信封（`qsEnc:2`）不需要密码，直接在这条命令里导完 ——
/// DPAPI 的钥匙是 Windows 账户，问用户要密码是要不到东西的。
///
/// ⚠ 和 `export_items` 一样，这条命令也是薄壳：选文件交给对话框，
///   "读文件 → 三道闸"在 `export::read_plain` 里（可单测）。见那函数的注释。
#[crate::t::command]
fn import_items(app: AppHandle) {
    win::log("import_items");
    // 上一次没输密码就放弃的那份，别留着让它的密码能解开
    if let Ok(mut g) = IMPORT_PENDING.lock() {
        *g = None;
    }
    let _ = app.run_on_main_thread(move || {
        let Some(p) = rfd::FileDialog::new()
            .set_title("导入 Quick Achieve 配置")
            .add_filter("QuickAchieve 配置", &["qsconf", "json"])
            .pick_file()
        else {
            win::log("import_items: cancelled");
            return;
        };
        let toast = |s: String| {
            let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", s));
        };
        /* 先看大小：`read_to_string` 一个 2GB 文件能把内存吃光，
         * 而这里只是想知道"是不是密文"，不值得为它冒这个险。 */
        match std::fs::metadata(&p) {
            Ok(m) if m.len() > MAX_BACKUP_BYTES => {
                toast("文件超过 32MB，确认选对了吗".to_string());
                return;
            }
            Ok(_) => {}
            Err(e) => {
                toast(format!("文件读不出来：{e}"));
                return;
            }
        }
        let head = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => {
                toast(format!("文件读不出来：{e}"));
                return;
            }
        };
        /* 只认信封头，不解析内容 —— 这一步的目的只是"要不要问密码"。
         * 真正的三道闸在 read_plain / parse 里，它们对明文和密文是同一套。 */
        if crypto::envelope_version(&head) == Some(1) {
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            win::log(&format!("import_items: 加密文件，等用户输密码（{name}）"));
            if let Ok(mut g) = IMPORT_PENDING.lock() {
                *g = Some(p);
            }
            let _ = APP.get().map(|a| {
                a.emit_to(
                    "settings",
                    "qs://import-need-password",
                    serde_json::json!({ "name": name }),
                )
            });
            return;
        }
        // 明文 / DPAPI：直接导完
        if let Err(e) = import_open(&p, None) {
            win::log(&format!("import_items rejected: {e}"));
            toast(e);
        }
    });
}

/// 导入的第二步：用户把密码输好了。
///
/// 密码**只用来解这一次的文件**，不写进配置、不进日志 ——
/// 它和「备份」页那个备份密码是两件事（虽然常常是同一个）。
///
/// # 为什么失败时要把路径放回去
///
/// 输错密码是最可能发生的重试场景。如果这里 `take()` 掉就不还了，
/// 用户第二次输对也没用 —— 得重新走一遍「选文件」。所以失败时**原样放回**，
/// 让前端能就地重输。
///
/// 返回 `Err` 而不是发 toast：错误要显示在密码框里（用户正盯着它），
/// toast 一闪就没了，用户还得猜是不是自己没点中。
#[crate::t::command]
fn import_with_password(password: String) -> Result<(), String> {
    win::log("import_with_password");
    let Some(p) = IMPORT_PENDING.lock().ok().and_then(|mut g| g.take()) else {
        return Err("没有待导入的文件了 —— 请重新选一次".to_string());
    };
    match import_open(&p, Some(&password)) {
        Ok(_) => {
            win::log("import_with_password: ok");
            Ok(())
        }
        Err(e) => {
            // 放回去，让人能就地改密码重试
            if let Ok(mut g) = IMPORT_PENDING.lock() {
                *g = Some(p);
            }
            win::log(&format!("import_with_password failed: {e}"));
            Err(e)
        }
    }
}

/// 用户在密码框上点了取消：丢掉待导入的那份。
///
/// 不丢也能用（下次 `import_items` 会覆盖），但留着一个"随时能被某个密码
/// 解开的路径"没有任何好处。
#[crate::t::command]
fn import_cancel() {
    if let Ok(mut g) = IMPORT_PENDING.lock() {
        *g = None;
    }
    win::log("import_cancel: 已丢弃待导入的文件");
}

/// 导出配置（含自定义图标的 data URL）到一个 json 文件，方便换机器 / 备份。
#[crate::t::command]
fn export_config(app: AppHandle) {
    win::log("export_config");
    let _ = app.run_on_main_thread(move || {
        // 默认文件名跟用户要求的备份命名口径一致：
        // 「文件名(详细时间).QuickAchieve」—— 后缀用软件名，资源管理器里
        // 不会一眼看成普通 json（用户原话：「也算是一定程度的加密」）。
        let mut dlg = rfd::FileDialog::new()
            .set_title("导出 Quick Achieve 配置")
            .set_file_name(format!("config({}).QuickAchieve", config::backup_stamp()))
            .add_filter("QuickAchieve 备份", &["QuickAchieve"]);
        // 默认就落在用户的备份目录里（没设过就是数据目录）
        let bdir = cfg_with(config::backup_dir_of);
        if bdir.is_dir() {
            dlg = dlg.set_directory(bdir);
        }
        let picked = dlg.save_file();
        let Some(p) = picked else {
            win::log("export_config: cancelled");
            return;
        };
        /* ⚠ v3.0.5：`to_string_pretty` → `to_string`。
         *
         * 这份文本紧接着就被 `crypto::seal` 加密（下面那段），写出去的是密文信封 ——
         * 没有任何人会看到里面的缩进。pretty 只是让加密输入白白多约 1.72× 字节，
         * 用户导出一次就多写一份更大的文件（里面还全是 OCR Key / WebDAV 密码 /
         * 收藏内容，属于"越少落盘越好"的那类数据）。
         *
         * ⚠ 兼容性：导入端 `serde_json::from_str` 对空白不敏感，
         *   用户手里已有的 pretty 格式导出文件照样能导入。 */
        let text = match serde_json::to_string(&config_view()) {
            Ok(s) => s,
            Err(e) => {
                win::log(&format!("export_config serialize failed: {e}"));
                return;
            }
        };
        // 备份里全是敏感数据（OCR Key、WebDAV 密码、收藏内容）。
        // v1.4.0：**没设密码也不许明文导出** —— `seal` 会退回 DPAPI。
        let text = match crypto::seal(&text, &cfg_with(|c| c.backup_password.clone())) {
            Ok(s) => s,
            Err(e) => {
                win::log(&format!("export_config encrypt failed: {e}"));
                let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", format!("加密失败：{e}")));
                return;
            }
        };
        // v2.23.18：导出也走原子写（半截的 .qsconf 会被当成"能导入的文件"）
    let ok = config::write_atomic(&p, text.as_bytes()).is_ok();
        win::log(&format!("export_config -> {} ok={ok}", p.display()));
        let msg = if ok { "配置已导出" } else { "写入失败，换个位置试试" };
        let _ = APP.get().map(|a| a.emit_to("settings", "qs://toast", msg));
    });
}

