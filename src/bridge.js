/* Quick Achieve 前端垫层：把 window.__TAURI__ 用 IPC 桥接回 Rust。
 *
 * 前端只用到三样东西（已核实）：
 *   · __TAURI__.core.invoke(cmd, args)
 *   · __TAURI__.event.listen(ev, cb)
 *   · __TAURI__.window.getCurrentWindow()
 *
 * 与原 Tauri 的差异：这里没有 Tauri 的 JS 运行时，全部由 Rust 侧
 * 自定义协议 + postMessage 实现。语义保持一致（invoke 返回 Promise）。
 */
(function () {
  if (window.__TAURI__ && window.__TAURI__.__qs) return;

  var pending = new Map();
  var seq = 0;
  var listeners = Object.create(null);
  var LABEL = '__QS_LABEL__';
  /* ⚠ v3.0.5：`pending` 的条目上限（见 `invoke` 里的说明）。
   * 正常情况下同时在飞的调用也就个位数；128 足够宽，又能在后端集体卡死时
   * 拦住"内存一直涨"。 */
  var PENDING_MAX = 128;

  window.__qsIpc = {
    resolve: function (id, ok, v) {
      var p = pending.get(id);
      if (!p) return;
      pending.delete(id);
      /* ⚠ v3.0.5：条目可能已经因超时被摘掉了（见 `invoke`）——
       * 那种情况下 `pending.get` 就是 undefined，上面已经 return。
       * 走到这里说明还在等，必须把超时定时器撤掉，否则它会在 N 秒后
       * 对一个已经 settle 的 Promise 再 reject 一次（无害但会多写一行日志）。 */
      if (p.timer) clearTimeout(p.timer);
      if (ok) {
        if (v && typeof v === 'object' && v.__qsRaw) {
          p.res(__qsB64ToBuf(v.__qsRaw));
        } else {
          p.res(v);
        }
      } else {
        var msg = typeof v === 'string' ? v : JSON.stringify(v);
        /* v2.23.15：命令失败**一定**在 log.txt 里留一行。
         *
         * 界面上有近百处 `invoke(...)` 是"发了就不管"的（点了按钮没反应
         * 那种），后端返回 Err 时前端只会产生一个未处理的 Promise rejection ——
         * 控制台里都看不到，用户那边就是"点了没反应"，事后完全没法查。
         * 这里顺手把「哪个命令、报了什么」写进日志（走同一条 IPC，不递归调用）。 */
        try {
          window.ipc.postMessage(
            JSON.stringify({
              id: ++seq,
              cmd: 'log_msg',
              args: { msg: '[ipc] 命令失败 ' + (p.cmd || '?') + ' → ' + msg },
            })
          );
        } catch (_) {}
        p.rej(new Error(msg));
      }
    },
  };

  window.__qsEmit = function (ev, payload) {
    var arr = listeners[ev];
    if (!arr) return;
    for (var i = 0; i < arr.length; i++) {
      try {
        arr[i]({ event: ev, id: 0, payload: payload });
      } catch (e) {
        console.error('[qs] listener error', ev, e);
      }
    }
  };

  function __qsB64ToBuf(s) {
    var bin = atob(s);
    var len = bin.length;
    var out = new Uint8Array(len);
    for (var i = 0; i < len; i++) out[i] = bin.charCodeAt(i);
    return out.buffer;
  }

  function invoke(cmd, args, opts) {
    return new Promise(function (res, rej) {
      /* ⚠⚠ v3.0.6（B2）：超时改成 **opt-in —— 默认不挂定时器**。
       *
       * # 为什么必须改回默认无超时
       *
       * v3.0.5 给**每一条**调用都挂了 30 秒硬上限，理由是"后端卡住时 Promise
       * 永远 pending，界面一直转圈"。但这条理由漏了一个事实：**30 秒对相当
       * 一批命令根本不够**，而这些命令本来是好的（改动前没有任何超时）。
       * 实测受影响的后端命令（它们的真实超时都 > 30s）：
       *   · `update_install`（下载安装包，分钟级）—— 用户点"更新并重启"，
       *     下载到第 30 秒前端 reject 报错，**后端却继续跑完并装好了**，
       *     用户看到的是"失败"而软件其实已经更新；
       *   · `trans_run` / `trans_test`（t.rs 注释明写"网络，25~90 秒"）；
       *   · `ocr_rerun` / `ocr_rescan`（main.rs 的 deadline = now + 90s）；
       *   · `icon_remove_bg`（ONNX 推理）、`shortcut_pick_icon` / `pick_icon`
       *     （icon_cmds.rs `recv_timeout(300s)`）；
       *   · `export_items` / `export_config`（300s）、`fav_add_image`（120s）、
       *     `img_tools` 三处（180s）；
       *   · `ai_matting` 模型下载（aimodels.rs **1800s = 30 分钟**）；
       *   · `webdav_*` 五个、`restore_backup_file`、`update_check`、`local_answer`。
       *
       * 文件对话框类**更确定会坏**：同步命令在主线程 `drain_ipc` 上阻塞，
       * `reply()` 走 `eval_in` 投递回主线程 —— 主线程正被文件对话框占着，
       * 回复根本送不回来，用户选完文件看到的是 30 秒前就弹出的超时错误。
       *
       * # 现在的规则
       *
       *   · **`opts.timeoutMs` 缺省 = 不挂定时器**，完全恢复改动前行为，
       *     零回归风险；
       *   · 只有调用方**显式**传 `opts.timeoutMs` 才挂定时器（给那些确实
       *     需要兜底、且已知时长上界的调用点用）；
       *   · `pending` 的**条目上限**（`PENDING_MAX`）保留 —— 它防的是"后端
       *     集体卡住时 Map 无限涨把页面内存吃光"，与超时是两件事，而且
       *     QA 已确认淘汰逻辑自洽（`Map` 迭代序 = 插入序、`oldest !== id`
       *     恒真、`resolve` 里 `clearTimeout` + `if (!p) return` 防二次 settle）。
       *
       * # 教训（写给以后改这里的人）
       *
       * v3.0.5 那句注释写着"慢命令由调用方用 `opts.timeoutMs` 传更长的上限"，
       * 但 `grep -rn timeoutMs ui/` **只命中 bridge.js 自身** —— 没有任何一个
       * 调用点真的传了第三个参数。**注释描述的是一个没接线的能力，代码里
       * 30s 却实打实地套在了每一条命令上。** 所以这次改成 opt-in，并且加了
       * `tools/check-bridge-timeout.js` 门禁钉住"默认路径不挂定时器"。
       *
       * 不要为了"防 pending 泄漏"再把默认超时加回来：真正的泄漏上界是
       * `PENDING_MAX`，它已经在了。 */
      var timeoutMs = opts && opts.timeoutMs;
      var id = ++seq;
      var timer = null;
      if (timeoutMs) {
        timer = setTimeout(function () {
          var p = pending.get(id);
          if (!p) return;
          pending.delete(id);
          try {
            window.ipc.postMessage(
              JSON.stringify({
                id: ++seq,
                cmd: 'log_msg',
                args: {
                  msg:
                    '[ipc] 命令超时（' +
                    timeoutMs +
                    'ms）' +
                    (p.cmd || '?'),
                },
              })
            );
          } catch (_) {}
          p.rej(new Error('命令 ' + (p.cmd || '?') + ' 超时（' + timeoutMs + 'ms）'));
        }, timeoutMs);
      }
      // 记下命令名：失败时要用它写日志（见上面 __qsIpc.resolve 的说明）
      pending.set(id, { res: res, rej: rej, cmd: cmd, timer: timer });
      /* 条目上限：超过就把最老的那条按超时处理。
       * `Map` 的迭代顺序就是插入顺序，所以 `keys().next()` 拿到的就是最老的。 */
      if (pending.size > PENDING_MAX) {
        var oldest = pending.keys().next().value;
        if (oldest !== undefined && oldest !== id) {
          var op = pending.get(oldest);
          pending.delete(oldest);
          if (op) {
            if (op.timer) clearTimeout(op.timer);
            op.rej(new Error('命令 ' + (op.cmd || '?') + ' 因排队过多被放弃'));
          }
        }
      }
      try {
        window.ipc.postMessage(
          JSON.stringify({ id: id, cmd: cmd, args: args || {} })
        );
      } catch (e) {
        pending.delete(id);
        if (timer) clearTimeout(timer);
        rej(e);
      }
    });
  }

  function listen(ev, cb) {
    (listeners[ev] || (listeners[ev] = [])).push(cb);
    return Promise.resolve(function () {
      var a = listeners[ev] || [];
      var i = a.indexOf(cb);
      if (i >= 0) a.splice(i, 1);
    });
  }

  /* 窗口代理：Tauri v2 里这些方法都是 Promise，这里保持一致。
     真正的窗口操作走对应的 Rust 命令（`__qs_window_op`，v3.0.5 补齐了实现）。

     ⚠ v3.0.5：`startDragging` 以前**根本不在这个对象上** —— `ui/lock.html` 和
     `ui/update.html` 都在 `mousedown` 里调 `getCurrentWindow().startDragging()`，
     调的是一个 undefined 方法，抛的 TypeError 又被外层 `try/catch` 吞掉，
     于是那两个无边框窗口"既不报错也拖不动"。现在补上转发。 */
  function winProxy() {
    function op(name, arg) {
      return invoke('__qs_window_op', { label: LABEL, op: name, arg: arg });
    }
    return {
      label: LABEL,
      startDragging: function () { return op('startDragging'); },
      setTitle: function (t) { return op('setTitle', t); },
      show: function () { return op('show'); },
      hide: function () { return op('hide'); },
      close: function () { return op('close'); },
      destroy: function () { return op('destroy'); },
      setFocus: function () { return op('setFocus'); },
      isVisible: function () { return op('isVisible').then(function (v) { return !!v; }); },
      minimize: function () { return op('minimize'); },
      unminimize: function () { return op('unminimize'); },
      setAlwaysOnTop: function (v) { return op('setAlwaysOnTop', v); },
      /* ⚠ 以下三个是**有意留空**的（前端零调用点，已全仓 grep 确认）：
       *   · setSize         —— 要改尺寸的窗口（横条 / 结果窗）都走各自专用的
       *                        Rust 命令（`layout_bar` / `grow_bar`），那里面有
       *                        尺寸上下限和 DPI 换算，不能从页面上随便设。
       *   · scaleFactor     —— 同理，DPI 换算统一在 Rust 侧做；这里返回 1
       *                        （= 不缩放）比返回一个假倍率安全。
       *   · onCloseRequested / once —— 需要后端在关窗时**回头通知**页面，
       *                        本宿主没有这条事件通道（`__qsEmit` 只覆盖
       *                        Rust 主动 emit 的事件）。关窗拦截一律在 Rust 侧
       *                        的 `on_window_event` 里做（见 main.rs）。
       * 保持空实现而不是删掉：删了会让"照 Tauri API 写的"页面直接 TypeError。 */
      setSize: function () { return Promise.resolve(); },
      innerSize: function () { return op('innerSize'); },
      scaleFactor: function () { return Promise.resolve(1); },
      onCloseRequested: function () { return Promise.resolve(function () {}); },
      once: function () {},
    };
  }

  var W = winProxy();
  window.__TAURI__ = {
    __qs: true,
    core: { invoke: invoke },
    event: {
      listen: listen,
      once: function (ev, cb) { return listen(ev, cb); },
      emit: function (ev, payload) {
        try {
          window.ipc.postMessage(
            JSON.stringify({ kind: 'emit', event: ev, payload: payload })
          );
        } catch (e) { /* ignore */ }
        return Promise.resolve();
      },
      emitTo: function (_t, ev, payload) {
        return window.__TAURI__.event.emit(ev, payload);
      },
    },
    window: {
      getCurrentWindow: function () { return W; },
      getCurrentWebviewWindow: function () { return W; },
      getAllWindows: function () { return Promise.resolve([W]); },
    },
    webviewWindow: {
      getCurrentWebviewWindow: function () { return W; },
    },
    app: {
      /* ⚠ v3.0.5：以前这里硬编码返回 `'2.0.0'`，而本程序早就到 3.0.x 了 ——
       * 一个会骗人的假版本号。现在由 `t.rs` 在建窗时把 `__QS_VERSION__`
       * 换成 `config::VERSION`（= Cargo.toml 的版本），版本号只有一个来源。
       *
       * ⚠ 当前**零调用点**（全仓 grep `app.version()` / `getVersion` 无命中）：
       * 这次改动不影响任何现有行为，只是把一个错误的常量换对了。 */
      version: function () { return Promise.resolve('__QS_VERSION__'); },
      getName: function () { return Promise.resolve('Quick Achieve'); },
    },
  };
})();
