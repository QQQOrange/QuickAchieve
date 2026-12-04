#!/usr/bin/env python3
"""CSP 验证用的本地 HTTP 服务器（v3.0.3）。

为什么用它：`tools/csp-probe` 那个 wry 探针卡在 tao 事件循环里（WebView2 的
`CreateCoreWebView2Controller` 要等一个还没就绪的父窗口），绕不出来。改用
**机器上已有的 Edge** —— 它和 WebView2 是同一个 Chromium 内核、同一套 CDP
注入机制，所以下面三条结论对 WebView2 同样成立：

  1. `Page.addScriptToEvaluateOnNewDocument`（≡ WebView2 的
     `AddScriptToExecuteOnDocumentCreated`，即 `bridge.js` / `window.__TAURI__`）
     是否受页面 CSP 约束；
  2. `Runtime.evaluate`（≡ `ExecuteScript`，即 `reply()` 回包）是否受约束；
  3. `script-src` 里的 sha256 hash 是否真的放行内联 `<script>`。

它**不碰** QuickAchieve 主程序（不装钩子、不抢热键、不动用户配置）。

用法：python serve.py <ui目录> <端口>
"""
import http.server
import hashlib
import base64
import os
import re
import socketserver
import sys
import threading

UI = sys.argv[1] if len(sys.argv) > 1 else "../../ui"
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 9455

CSP_HEAD = (
    "default-src 'self' qs:; "
    "style-src 'self' 'unsafe-inline'; "
    "img-src 'self' qs: data:; "
    "font-src 'self'; "
    "connect-src 'self' qs:; "
    "frame-src 'self' qs:; "
    "object-src 'none'; "
    "base-uri 'none'; "
    "form-action 'none'; "
    "frame-ancestors 'self'; "
    "script-src 'self'"
)


def inline_script_bodies(raw: bytes):
    """与 src/t.rs::inline_script_bodies() 同算法：script data 状态机 + CRLF 归一。"""
    # 输入流预处理：CRLF / 裸 CR → LF
    norm = raw.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    s = norm
    out = []
    i = 0
    n = len(s)

    def tag_end(at):
        return at < n and s[at : at + 1] in (b">", b"/", b" ", b"\t", b"\n", b"\r", b"\x0c")

    def find_close(start):
        j = start
        while True:
            k = s.find(b"</script", j)
            if k < 0:
                return None
            if tag_end(k + 8):
                return k
            j = k + 8

    while True:
        op = s.find(b"<script", i)
        if op < 0:
            break
        gt = s.find(b">", op)
        if gt < 0:
            break
        attrs = s[op + 7 : gt]
        body_start = gt + 1
        if b"src=" in attrs.lower():
            i = body_start
            continue
        p = body_start
        esc = dbl = False
        close = None
        while p < n:
            if not esc:
                if s.startswith(b"<!--", p):
                    esc = True
                    p += 4
                else:
                    close = find_close(p)
                    break
            elif not dbl:
                if s.startswith(b"-->", p):
                    esc = False
                    p += 3
                elif s.startswith(b"<script", p) and tag_end(p + 7):
                    dbl = True
                    p += 7
                else:
                    close = find_close(p)
                    break
            else:
                if s.startswith(b"-->", p):
                    dbl = False
                    esc = False
                    p += 3
                elif s.startswith(b"</script", p) and tag_end(p + 8):
                    dbl = False
                    p += 8
                else:
                    p += 1
        if close is None:
            break
        out.append(s[body_start:close])
        i = close + 8
    return out


def compute_hashes():
    seen = set()
    for name in sorted(os.listdir(UI)):
        if not name.endswith(".html"):
            continue
        p = os.path.join(UI, name)
        try:
            raw = open(p, "rb").read()
        except OSError:
            continue
        for body in inline_script_bodies(raw):
            seen.add("sha256-" + base64.b64encode(hashlib.sha256(body).digest()).decode())
    return sorted(seen)


HASHES = compute_hashes()
CSP = CSP_HEAD + "".join(" '%s'" % h for h in HASHES)


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        sys.stderr.write("[http] " + (fmt % args) + "\n")

    def do_GET(self):
        path = self.path.split("?", 1)[0].lstrip("/") or "index.html"
        # 探针页：故意放一段**不在** hash 列表里的内联脚本，
        # 用来确认「未被授权的内联脚本确实会被拦」。
        if path == "__probe.html":
            body = (
                b"<!doctype html><html><head><meta charset=utf-8></head><body>"
                b"<script>window.__INLINE_OK__ = true; window.__INLINE_TAG__ = 'authorized';</script>"
                b"<script>window.__INLINE_EVIL__ = true;</script>"
                b"<script src='probe-ext.js'></script>"
                b"<a id=lnk href='#' onclick=\"window.__ONCLICK__=true\">x</a>"
                b"</body></html>"
            )
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "probe-ext.js":
            body = b"window.__EXT_OK__ = true;"
            self.send_response(200)
            self.send_header("Content-Type", "application/javascript")
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return

        full = os.path.join(UI, path)
        if not os.path.isfile(full):
            self.send_error(404, path)
            return
        raw = open(full, "rb").read()
        ctype = "text/html; charset=utf-8" if path.endswith(".html") else "application/javascript"
        self.send_response(200)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Security-Policy", CSP)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


if __name__ == "__main__":
    sys.stderr.write("HASH_COUNT=%d\n" % len(HASHES))
    for h in HASHES:
        sys.stderr.write("HASH %s\n" % h)
    sys.stderr.write("CSP=%s\n" % CSP)
    # 把 probe 页那段**授权**脚本的 hash 也加进去，让它能跑
    auth = "sha256-" + base64.b64encode(
        hashlib.sha256(
            b"window.__INLINE_OK__ = true; window.__INLINE_TAG__ = 'authorized';"
        ).digest()
    ).decode()
    CSP = CSP_HEAD + "".join(" '%s'" % h for h in sorted(set(HASHES) | {auth}))
    globals()["CSP"] = CSP
    sys.stderr.write("CSP_WITH_PROBE=%s\n" % CSP)
    with Server(("127.0.0.1", PORT), Handler) as httpd:
        sys.stderr.write("READY port=%d\n" % PORT)
        sys.stderr.flush()
        httpd.serve_forever()
