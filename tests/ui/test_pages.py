"""Every page in src/ui loads under the app's CSP without errors, in light and dark.

Run: python tests/ui/test_pages.py
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from harness import CSP, UI, close_page, open_page, run  # noqa: E402

PAGES = sorted(p.name for p in UI.glob("*.html"))


def test_every_page_loads_clean_in_light_and_dark(browser, base):
    assert PAGES, "no pages found in src/ui"
    for name in PAGES:
        for scheme in ("light", "dark"):
            page = open_page(browser, base, name, scheme=scheme)
            assert page.title(), f"{name} has no <title>"
            assert page.get_attribute("html", "lang"), f"{name} has no lang attribute"
            close_page(page)


def test_csp_blocks_inline_script(browser, base):
    """Guards the harness itself: an inline script must be reported, as in the real app."""
    assert "script-src 'self'" in CSP and "unsafe-inline" not in CSP.split("script-src")[1].split(";")[0]
    page = open_page(browser, base, PAGES[0])
    page.evaluate("""() => { const s = document.createElement('script'); s.textContent = 'window.__ran = 1'; document.body.append(s); }""")
    assert page.evaluate("window.__ran") is None, "inline script ran despite the CSP"
    page.errors.clear()  # the blocked script logs a console error; that is the point here
    try:
        close_page(page)
    except AssertionError as e:
        assert "CSP violations" in str(e), e
    else:
        raise AssertionError("CSP violation was not reported")


if __name__ == "__main__":
    run([test_every_page_loads_clean_in_light_and_dark, test_csp_blocks_inline_script])
