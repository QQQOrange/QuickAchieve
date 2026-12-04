//! AI 抠图：模型管理（多版本 / 量化）+ 推理命令 + 模型存放位置。
//!
//! v3.0.3 从 `main.rs` 按域拆出。命令签名与前端调用一字未改；
//! 注册靠 `generate_handler!` 里的 `mod::cmd` 路径（v3.0.3 起支持）。
//!
//! 依赖 crate 根的私有项（子模块可见）：`app`, `broadcast`, `st`, `try_st`

use super::*;

/* ══════════════════════════════════════════════════════════════════════════
 * r80：AI 抠图（模型管理 + 推理）
 *
 * 设计口径（用户原话）：
 *   「图标的编辑功能处于可选，在设置通用里面打开，打开之后就会验证本地有没有
 *     这个模型，有的话就直接调用，没有的话那要下载，会弹出下载窗口以及下载
 *     进度条，而这个（模型）本身不包含在安装包之内」
 *   「模型分为多个版本，还有量化的版本，大小可选，在设置当中提供不同的量化版本」
 *
 * 所以：
 *   · 开关默认关（`ai_matting_enable`，见 config.rs 的取舍说明）
 *   · 模型**不入包**，由用户选版本后下载（4.4MB ~ 168MB）
 *   · 下载有进度条、可取消、有 SHA256 校验
 *   · 推理失败/模型缺失时**静默回退**本地颜色解混（用户不会拿到"点了没反应"）
 * ══════════════════════════════════════════════════════════════════════════ */

/// AI 抠图的整体状态（设置页据此决定显示什么）。
///
/// 返回值设计成"一次调用拿到全部信息"：设置页打开时调一次就够了，
/// 不用为了"有没有 dll / 有没有模型 / 选了哪个"分别调三次。
#[crate::t::command]
fn ai_matting_status() -> Value {
    let cfg = match st().cfg.lock() {
        Ok(c) => c,
        Err(_) => return json!({ "error": "配置锁被占用" }),
    };
    let enabled = cfg.ai_matting_enable;
    // 用户没选过就用推荐项
    let cur_id = if cfg.ai_matting_model.trim().is_empty() {
        aimodels::default_id().to_string()
    } else {
        cfg.ai_matting_model.clone()
    };
    drop(cfg);

    /* r91：`runtime_available()` 移到**一次性独立线程**里跑。
     *
     * ## 为什么（全盘审视时发现的健壮性问题）
     *
     * `ort` 加载 dll 失败时会 `panic!`（`lib.rs:111` 的 `unwrap_or_else`）。
     * `runtime_available()` 里虽有 `catch_unwind` 兜底，但：
     *   1. panic 仍然会把线程局部状态弄脏（allocator / TLS），
     *      在 **Tauri 的命令线程**上这么干，理论上能波及后续所有命令；
     *   2. `catch_unwind` 捕获后，Rust 的 panic 语义里后续代码处于
     *      "已观察到 panic"状态 —— 编译器可以据此做它想做的优化，
     *      跨过这种边界继续跑属于未定义行为的灰色地带。
     *
     * 用户的真实日志里出现过一次这种 PANIC（程序没死，但那个线程废了）。
     * 独立线程跑：panic 就 panic 在那个一次性线程里，主线程完全无感 ——
     * 这才是"优雅降级"的正确姿势。代价是每次查询多一次线程创建（微秒级，
     * 相对 dll 加载的毫秒级完全免费）。
     *
     * ⚠ 必须是 `join`（等结果），不能 detach —— 命令要返回值。 */
    let runtime = match std::thread::spawn(crate::aimatte::runtime_available).join() {
        Ok(v) => v,
        Err(_) => {
            // 线程里 panic 了（dll 缺失/损坏）—— 等价于"不可用"
            win::log("ai_matting_status: 探测线程 panic（多半是 onnxruntime.dll 缺失或损坏）→ 当作不可用");
            false
        }
    };
    let runtime_file = aimodels::runtime_ready();
    let cur_ready = aimodels::is_ready(&cur_id);
    json!({
        "enable": enabled,
        // 运行库文件在不在（缺它 → 引导去下载）
        "runtimeFile": runtime_file,
        // 能不能真的加载起来
        "runtime": runtime,
        "runtimeDir": aimodels::models_dir().to_string_lossy(),
        "current": cur_id,
        "currentReady": cur_ready,
        // 能不能真的用：开关开了 + 运行库能加载 + 模型就绪
        "usable": enabled && runtime && cur_ready,
        // 体积同时给"人类可读"版本：前端就不必再实现一套格式化
        // （两处各写一份迟早会不一致）
        "models": aimodels::downloaded_with_size(),
        /* v1.2.0：模型资产所在的 Release 页。
         *
         * 用户要求「模型就不用一起上传了，只是提示说在哪一个版本页面可以下载就可以了」——
         * 所以界面上要能**明确告诉用户**"模型在哪个页下载"。这个值与
         * `aimodels::ASSET_RELEASE_TAG` 是同一个来源，不会和实际下载地址脱节
         * （有单测钉着两者一致）。 */
        "assetTag": aimodels::ASSET_RELEASE_TAG,
        "assetPage": format!(
            "{}/tag/{}",
            crate::update::RELEASES_URL,
            aimodels::ASSET_RELEASE_TAG
        ),
    })
}

/// 选择当前使用哪个模型（已下载的直接生效；没下载的前端会引导去下载）。
#[crate::t::command]
fn ai_matting_select(id: String) -> Result<Value, String> {
    if aimodels::find(&id).is_none() {
        return Err(format!("未知的模型：{id}"));
    }
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("配置锁被占用".to_string()),
        };
        cfg.ai_matting_model = id.clone();
        config::save_deferred(&cfg);
    }
    broadcast();
    win::log(&format!("ai_matting_select: {id}"));
    Ok(ai_matting_status())
}

/// 切换 AI 抠图总开关。
#[crate::t::command]
pub(crate) fn ai_matting_enable(on: bool) -> Result<Value, String> {
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("配置锁被占用".to_string()),
        };
        cfg.ai_matting_enable = on;
        config::save_deferred(&cfg);
    }
    broadcast();
    win::log(&format!("ai_matting_enable: {on}"));
    Ok(ai_matting_status())
}

/// 删除已下载的模型（腾空间）。
#[crate::t::command]
fn ai_matting_remove(id: String) -> Result<Value, String> {
    aimodels::remove(&id)?;
    win::log(&format!("ai_matting_remove: {id}"));
    Ok(ai_matting_status())
}

/// 下载一个模型 + （首次时）**运行库**（后台线程，通过事件推进度）。
///
/// # 为什么把运行库也放这条链路里
///
/// 用户原话：「这个运行库默认不下载，在点击打开 ai 抠图之后，会随着模型一起下载，
/// 并且跟模型储存在一起」。所以用户点「下载」时，程序会：
///   1. 先看运行库在不在 → 不在就先下它（69MB 的 zip，解出 11.8MB 的 dll）
///   2. 再下模型
/// 两个文件都落在同一个目录（默认是「软件目录/抠图模型」）。
///
/// 为什么必须异步：168MB 的模型在弱网下要十几分钟，同步命令会把
/// WebView 的消息循环卡死（整个设置页点不动）。
///
/// 进度事件 `model-download` 的载荷：
///   `{ "id": ..., "phase": "runtime"|"downloading"|"done"|"error"|"canceled",
///      "done": N, "total": M, "pct": 0..100, "msg": ... }`
#[crate::t::command]
fn ai_matting_download(app: AppHandle, id: String) -> Result<(), String> {
    let Some(spec) = aimodels::find(&id) else {
        return Err(format!("未知的模型：{id}"));
    };
    /* r80o：**允许并行下载** —— 用户明确要求
     * 「运行库跟每一个模型都可以同时下载，也都要单独下」。
     *
     * 所以这里**不再有全局下载锁**。并行的安全性由两件事保证：
     *   1. 每个模型用自己的 `.part`（文件名里带模型 id），互不覆盖
     *   2. 运行库是同一个文件，由 `aimodels::ensure_runtime` 做"只让一个线程下、
     *      其它线程等它下完"的门闩 —— 不会重复下 69MB
     *
     * ⚠ 历史教训（r80i）：曾经并发下同一个 `onnxruntime.zip`，互相删文件、
     * 读到半个 zip，日志里每个源都报"解压失败 找不到 EOCD"。
     * 现在 zip 用唯一文件名，运行库又有门闩，这个坑堵死了。 */
    win::log(&format!("ai_matting_download: 开始 {}", spec.id));
    std::thread::spawn(move || {
        let ev = |payload: Value| {
            let _ = app.emit(aimodels::EVENT_PROGRESS, payload);
        };

        /* ---- 第 1 步：运行库（不在就先下；已有别的线程在下就等它）---- */
        if !aimodels::runtime_ready() {
            let mut last_rt = 0i64;
            let r = aimodels::ensure_runtime(&mut |stage, done, total| {
                if stage == "runtime-wait" {
                    // 别的线程正在下运行库 —— 告诉界面"在等"，别让它看着像卡死
                    ev(json!({
                        "id": spec.id, "phase": "runtime-wait",
                        "done": 0, "total": total, "pct": 0,
                    }));
                    return;
                }
                let pct = (done.saturating_mul(100)).checked_div(total).unwrap_or(0) as i64;
                if pct != last_rt {
                    last_rt = pct;
                    ev(json!({
                        "id": spec.id, "phase": "runtime",
                        "done": done, "total": total, "pct": pct,
                    }));
                }
            });
            match r {
                Ok(_) => win::log(&format!("ai_matting_download: {} 运行库就绪", spec.id)),
                Err(e) if e == "__CANCELED__" => {
                    ev(json!({ "id": spec.id, "phase": "canceled", "msg": "已取消" }));
                    return;
                }
                Err(e) => {
                    win::log(&format!("ai_matting_download: 运行库失败 {e}"));
                    ev(json!({ "id": spec.id, "phase": "error", "msg": format!("运行库下载失败：{e}") }));
                    return;
                }
            }
        }

        /* ---- 第 2 步：模型 ---- */
        ev(json!({ "id": spec.id, "phase": "downloading", "done": 0, "total": spec.bytes, "pct": 0 }));
        let mut last = 0i64;
        let r = aimodels::download(spec, &mut |done, total| {
            let pct = (done.saturating_mul(100)).checked_div(total).unwrap_or(0) as i64;
            if pct != last {
                last = pct;
                ev(json!({
                    "id": spec.id, "phase": "downloading",
                    "done": done, "total": total, "pct": pct,
                }));
            }
        });
        match r {
            Ok((bytes, sha)) => {
                win::log(&format!(
                    "ai_matting_download: {} 完成 {} 字节 sha={}",
                    spec.id,
                    bytes,
                    &sha[..8.min(sha.len())]
                ));
                ev(json!({
                    "id": spec.id, "phase": "done",
                    "done": bytes, "total": bytes, "pct": 100,
                }));
            }
            Err(e) if e == "__CANCELED__" => {
                win::log(&format!("ai_matting_download: {} 用户取消", spec.id));
                ev(json!({ "id": spec.id, "phase": "canceled", "msg": "已取消" }));
            }
            Err(e) => {
                win::log(&format!("ai_matting_download: {} 失败 {e}", spec.id));
                ev(json!({ "id": spec.id, "phase": "error", "msg": e }));
            }
        }
    });
    Ok(())
}

/// **单独下载运行库**（r80p 新增）。
///
/// 用户要求：「这个运行库一直是没下下来，这个你也要优化一下具体的下载方式，
/// 也要在设置通用 ai 抠图里面提供一个下载的选项」。
///
/// 所以给运行库一个独立入口，不必非点某个模型才触发。
/// 进度事件的 `id` 用固定值 `__runtime__`，前端据此定位到运行库那一行。
#[crate::t::command]
fn ai_runtime_download(app: AppHandle) -> Result<(), String> {
    if aimodels::runtime_ready() {
        return Ok(()); // 已经在，不必再下
    }
    win::log("ai_runtime_download: 开始");
    std::thread::spawn(move || {
        let ev = |payload: Value| {
            let _ = app.emit(aimodels::EVENT_PROGRESS, payload);
        };
        let mut last = -1i64;
        let r = aimodels::ensure_runtime(&mut |stage, done, total| {
            if stage == "runtime-wait" {
                ev(json!({ "id": "__runtime__", "phase": "runtime-wait", "done": 0, "total": total, "pct": 0 }));
                return;
            }
            let pct = (done.saturating_mul(100)).checked_div(total).unwrap_or(0) as i64;
            if pct != last {
                last = pct;
                ev(json!({
                    "id": "__runtime__", "phase": "runtime",
                    "done": done, "total": total, "pct": pct,
                }));
            }
        });
        match r {
            Ok(p) => {
                win::log(&format!("ai_runtime_download: 完成 {}", p.display()));
                ev(json!({ "id": "__runtime__", "phase": "done", "done": 1, "total": 1, "pct": 100 }));
            }
            Err(e) if e == "__CANCELED__" => {
                ev(json!({ "id": "__runtime__", "phase": "canceled", "msg": "已取消" }));
            }
            Err(e) => {
                win::log(&format!("ai_runtime_download: 失败 {e}"));
                ev(json!({ "id": "__runtime__", "phase": "error", "msg": e }));
            }
        }
    });
    Ok(())
}

/// 取消正在进行的下载。
#[crate::t::command]
fn ai_matting_cancel() {
    aimodels::request_cancel();
}

/* ══ r80g：模型存放位置（用户要求「直达位置 + 可改位置 + 自动迁移」）══ */

/// 模型目录信息：当前路径 + 是不是自定义的 + 默认路径 + 各模型在不在。
///
/// 一次给全，设置页不必分几次问。
#[crate::t::command]
fn ai_model_dir_info() -> Value {
    let cur = aimodels::models_dir();
    // ⚠ 用 preferred_dir（"正常情况下应该在的位置"），不用 default_dir
    //   （那是"exe 目录不可写时的兜底"）—— 否则界面显示的默认位置与实际不符。
    let def = aimodels::preferred_dir();
    let custom = crate::try_st()
        .and_then(|s| s.cfg.lock().ok())
        .map(|c| !c.ai_model_dir.trim().is_empty())
        .unwrap_or(false);
    let items: Vec<Value> = aimodels::MODELS
        .iter()
        .map(|m| {
            let p = cur.join(format!("{}.onnx", m.id));
            let size = std::fs::metadata(&p).map(|x| x.len()).unwrap_or(0);
            json!({
                "id": m.id, "name": m.name,
                "found": size > 0,
                "size": size,
                "sizeText": aimodels::human_size(if size > 0 { size } else { m.bytes }),
            })
        })
        .collect();
    json!({
        "dir": cur.to_string_lossy(),
        "defaultDir": def.to_string_lossy(),
        "custom": custom,
        "exists": cur.exists(),
        "items": items,
    })
}

/// 选一个新的模型目录，并**自动把已有模型迁移过去**。
///
/// 返回 `{"cancel":true}`（用户取消）/ `{"ok":true,"moved":N,"dir":"...","failed":[...]}`。
///
/// 为什么迁移放在这里（而不是让前端分两步调）：选完目录必须**立刻**迁移 ——
/// 中间隔一次 IPC 往返，万一失败或被打断，用户就处于"配置指向新目录、
/// 但模型还在旧目录"的夹缝状态，表现是"模型明明下过却用不了"。
#[crate::t::command]
fn ai_model_dir_pick(app: AppHandle) -> Result<Value, String> {
    let old = aimodels::models_dir();
    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    let _ = app.run_on_main_thread(move || {
        let picked = rfd::FileDialog::new()
            .set_title("选一个目录放 AI 模型（会自动把已有模型迁过去）")
            .pick_folder();
        let _ = tx.send(picked);
    });
    let picked = match rx.recv_timeout(std::time::Duration::from_secs(180)) {
        Ok(p) => p,
        Err(_) => return Err("目录选择超时".to_string()),
    };
    let Some(dir) = picked else {
        return Ok(json!({ "cancel": true }));
    };

    // 迁移：先复制后删源（跨盘 rename 会失败，见 aimodels::migrate_all 的注释）
    let (moved, failed) = aimodels::migrate_all(&old, &dir);
    win::log(&format!(
        "ai_model_dir_pick: {} -> {} 迁移 {moved} 个，失败 {}",
        old.display(),
        dir.display(),
        failed.len()
    ));
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("配置锁被占用".to_string()),
        };
        cfg.ai_model_dir = dir.to_string_lossy().to_string();
        config::save_deferred(&cfg);
    }
    broadcast();
    Ok(json!({
        "ok": true,
        "dir": dir.to_string_lossy(),
        "moved": moved,
        "failed": failed,
    }))
}

/// 把模型目录恢复成默认位置（同样会迁移已有模型）。
#[crate::t::command]
fn ai_model_dir_reset() -> Result<Value, String> {
    let old = aimodels::models_dir();
    // ⚠ 用 preferred_dir（"正常情况下应该在的位置"），不用 default_dir
    //   （那是"exe 目录不可写时的兜底"）—— 否则界面显示的默认位置与实际不符。
    let def = aimodels::preferred_dir();
    let (moved, failed) = aimodels::migrate_all(&old, &def);
    {
        let mut cfg = match st().cfg.lock() {
            Ok(c) => c,
            Err(_) => return Err("配置锁被占用".to_string()),
        };
        cfg.ai_model_dir = String::new();
        config::save_deferred(&cfg);
    }
    broadcast();
    win::log(&format!("ai_model_dir_reset: 迁回默认，{moved} 个"));
    Ok(json!({ "ok": true, "dir": def.to_string_lossy(), "moved": moved, "failed": failed }))
}

/// 用资源管理器打开模型目录（用户要求「直达模型储存位置的按钮」）。
///
/// 目录不存在时先建出来 —— 用户点这个按钮就是想"看看里面有什么"，
/// 打开一个不存在的路径只会弹错误框。
#[crate::t::command]
fn ai_model_dir_open() {
    let dir = aimodels::models_dir();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
    // 打开资源管理器是 ShellExecute（阻塞）—— 这是同步命令，别压在主线程上
    let _ = open::that_detached(&dir);
}

/// 清理下载残留与旧位置的模型（r80i）。
///
/// 用户要求：「原来已经把模型都下了一遍，现在在软件里面已经把模型位置做了修改，
/// 那么原来的版本的好像还在一开始下载的位置，需要你做进一步的清除」。
///
/// 清理口径见 `aimodels::cleanup_stale`：只删**确定是垃圾**的
/// （`.part` / `.zip` / 旧位置的 `.onnx`），当前模型目录里的 `.onnx` 一个不碰。
#[crate::t::command]
fn ai_cleanup_stale() -> Value {
    let (removed, bytes) = aimodels::cleanup_stale();
    json!({
        "ok": true,
        "count": removed.len(),
        "bytes": bytes,
        "sizeText": aimodels::human_size(bytes),
        // 把删了哪些列出来 —— 用户要求"做清除"，那就该看得见清了什么
        "items": removed,
    })
}

