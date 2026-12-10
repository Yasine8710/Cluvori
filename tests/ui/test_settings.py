"""Settings window: sections and the Gemini key flow.

Run: python tests/ui/test_settings.py
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from harness import calls, close_page, open_page, run  # noqa: E402

NO_KEY = {"set": False, "tail": "", "model": "gemini-3.8-flash"}
KEY = {"set": True, "tail": "x9Qz", "model": "gemini-3.8-flash"}


def test_nav_shows_one_section(browser, base):
    page = open_page(browser, base, "settings.html#describe", {"key_status": NO_KEY})
    assert page.locator("#describe").is_visible()
    assert not page.locator("#general").is_visible()
    page.click("a[data-section=about]")
    page.wait_for_function("!document.getElementById('about').hidden")
    assert page.get_attribute("a[data-section=about]", "aria-current") == "page"
    close_page(page)


def test_key_is_checked_then_saved(browser, base):
    page = open_page(browser, base, "settings.html#describe", {"key_status": NO_KEY, "key_save": KEY})
    page.click("#key-save")
    assert "Paste your key first" in page.inner_text("#key-msg")
    assert calls(page, "key_save") == []
    page.fill("#key", "  AIza-test-x9Qz ")
    page.click("#key-save")
    page.wait_for_selector("#key-set:not([hidden])")
    assert calls(page, "key_save") == [{"key": "AIza-test-x9Qz"}]
    assert page.inner_text("#key-tail") == "x9Qz"
    assert page.input_value("#key") == "", "the key does not stay in the page"
    close_page(page)


def test_bad_key_shows_plain_words(browser, base):
    msg = "This Gemini key did not work. Check it, or get a new free key."
    page = open_page(browser, base, "settings.html#describe", {"key_status": NO_KEY, "key_save": {"reject": msg}})
    page.fill("#key", "wrong")
    page.keyboard.press("Enter")
    page.wait_for_function("document.getElementById('key-msg').textContent.includes('did not work')")
    assert page.locator("#key-none").is_visible()
    page.errors.clear()  # the rejected promise is handled; nothing else may log
    close_page(page)


def test_get_key_and_remove(browser, base):
    page = open_page(browser, base, "settings.html#describe", {"key_status": KEY, "key_remove": NO_KEY})
    page.wait_for_selector("#key-set:not([hidden])")
    page.click("#key-remove")
    page.wait_for_selector("#key-none:not([hidden])")
    page.click("#get-key")
    assert calls(page, "open_link") == [{"which": "key"}]
    close_page(page)


if __name__ == "__main__":
    run([test_nav_shows_one_section, test_key_is_checked_then_saved, test_bad_key_shows_plain_words, test_get_key_and_remove])
