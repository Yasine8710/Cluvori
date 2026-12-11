"""Shared harness for page tests: serves src/ui under the app's real CSP, stubs window.__TAURI__.

A test opens a page with `open_page(browser, base, "settings.html", responses={...})` (a response may
be a value, `{"reject": msg}`, or `{"echo": arg}` to return that argument), then reads
`calls(page)` to see which commands the page invoked. Every page is checked for console errors,
page errors and CSP violations when it closes (`close_page`).
"""
import functools
import http.server
import json
import pathlib
import threading

ROOT = pathlib.Path(__file__).resolve().parents[2]
UI = ROOT / "src" / "ui"
OUT = ROOT / "results" / "ui"
CSP = json.loads((ROOT / "src" / "app" / "tauri.conf.json").read_text(encoding="utf-8"))["app"]["security"]["csp"]

VIOLATIONS: list[str] = []

STUB = """
window.__calls = [];
window.__handlers = {};
window.__responses = %s;
window.__TAURI__ = {
  core: { invoke(cmd, args) {
    __calls.push([cmd, args ?? null]);
    const r = __responses[cmd];
    if (r && r.reject !== undefined) return Promise.reject(r.reject);
    if (r && r.echo !== undefined) return Promise.resolve(args?.[r.echo] ?? null);
    return Promise.resolve(r ?? null);
  } },
  event: {
    listen(name, cb) { (__handlers[name] ||= []).push(cb); return Promise.resolve(() => {}); },
    emit(name, payload) { (__handlers[name] || []).forEach((cb) => cb({ payload })); return Promise.resolve(); },
  },
};
window.__emit = (n, p) => window.__TAURI__.event.emit(n, p);
"""


def serve():
    """Starts a local server for src/ui and returns its base URL."""

    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def end_headers(self):
            self.send_header("Content-Security-Policy", f"{CSP}; report-uri /__csp")
            self.send_header("Cache-Control", "no-store")
            super().end_headers()

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            VIOLATIONS.append(body.decode("utf-8", "replace")[:300])
            self.send_response(204)
            self.end_headers()

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Handler, directory=str(UI)))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{srv.server_address[1]}"


def open_page(browser, base, name, responses=None, scheme="light"):
    page = browser.new_page(color_scheme=scheme)
    page.errors = []
    page.on("console", lambda m: m.type == "error" and page.errors.append(m.text))
    page.on("pageerror", lambda e: page.errors.append(str(e)))
    page.add_init_script(STUB % json.dumps(responses or {}))
    page.goto(f"{base}/{name}")
    page.wait_for_load_state("load")
    if name == "search.html":
        # As the app does when the shortcut fires. Reduced motion keeps the opening short; tests
        # type once the bar is open, as a person does (Playwright's fill mid-animation leaves
        # the caret at the start).
        page.emulate_media(reduced_motion="reduce")
        page.evaluate("__emit('search-open')")
        page.wait_for_selector("#bar.open.ready")
    return page


def calls(page, cmd=None):
    got = page.evaluate("__calls")
    return [a for c, a in got if c == cmd] if cmd else got


def close_page(page):
    """Fails the test on any console error, page error or CSP violation, then closes the page."""
    page.wait_for_timeout(100)  # CSP reports arrive after the event that caused them
    errors, bad = list(page.errors), list(VIOLATIONS)
    VIOLATIONS.clear()
    page.close()
    assert not errors, f"page errors: {errors}"
    assert not bad, f"CSP violations: {bad}"


def run(tests):
    """Runs `tests` (functions taking browser, base) in headless Edge; exits 1 on any failure."""
    import sys
    import traceback

    from playwright.sync_api import sync_playwright

    OUT.mkdir(parents=True, exist_ok=True)
    base = serve()
    failed = 0
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="msedge", headless=True)
        for t in tests:
            try:
                t(browser, base)
                print(f"ok   {t.__name__}")
            except Exception:
                failed += 1
                print(f"FAIL {t.__name__}")
                traceback.print_exc()
        browser.close()
    print(f"{len(tests) - failed} passed, {failed} failed")
    sys.exit(1 if failed else 0)
