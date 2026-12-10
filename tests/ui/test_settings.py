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


def info(**kw):
    base = {"enabled": False, "running": False, "done": 0, "total": 0, "described": 0, "skipped": 0,
            "paused_until": 0, "reason": "", "folders": [r"C:\u\Pictures", r"C:\u\Videos"],
            "pending": 129, "days": 1, "key": True}
    base.update(kw)
    return base


def test_nothing_is_turned_on_before_consent(browser, base):
    page = open_page(browser, base, "settings.html#photos", {"key_status": KEY, "looks_info": info(), "looks_enable": info(enabled=True)})
    page.wait_for_selector("#look-off:not([hidden])")
    page.click("#look-start")
    assert page.locator("#look-consent").is_visible()
    text = page.inner_text("#look-consent")
    for words in ["512 px", "without location", "improve its products", "people at Google", "Never sent", "Pictures, Videos", "129 photos and videos"]:
        assert words in text, words
    assert calls(page, "looks_enable") == [], "opening the consent screen sends nothing"
    page.click("#look-no")
    assert calls(page, "looks_enable") == []
    assert page.locator("#look-off").is_visible()
    page.click("#look-start")
    page.click("#look-yes")
    page.wait_for_selector("#look-on:not([hidden])")
    assert calls(page, "looks_enable") == [{"on": True}]
    close_page(page)


def test_turn_off_and_delete_needs_two_clicks(browser, base):
    on = info(enabled=True, described=410, pending=1570)
    page = open_page(browser, base, "settings.html#photos", {"key_status": KEY, "looks_info": on, "looks_enable": info(), "looks_clear": on})
    page.wait_for_selector("#look-on:not([hidden])")
    assert "410" in page.inner_text("#look-state")
    page.click("#look-clear")
    assert calls(page, "looks_clear") == []
    page.click("#look-clear")
    assert len(calls(page, "looks_clear")) == 1
    page.click("#look-stop")
    page.wait_for_selector("#look-off:not([hidden])")
    assert calls(page, "looks_enable") == [{"on": False}]
    close_page(page)


def test_no_key_points_to_describing(browser, base):
    page = open_page(browser, base, "settings.html#photos", {"key_status": NO_KEY, "looks_info": info(key=False)})
    page.wait_for_selector("#look-nokey:not([hidden])")
    assert not page.locator("#look-off").is_visible()
    page.click("#look-nokey button")
    page.wait_for_selector("#describe:not([hidden])")
    close_page(page)


def test_paused_at_the_daily_limit_says_so(browser, base):
    page = open_page(browser, base, "settings.html#photos", {"key_status": KEY, "looks_info": info(enabled=True, reason="limit", paused_until=1796889600, described=120)})
    page.wait_for_selector("#look-on:not([hidden])")
    assert "daily free limit" in page.inner_text("#look-state")
    close_page(page)


def test_look_folders_add_and_remove(browser, base):
    page = open_page(browser, base, "settings.html#photos", {
        "key_status": KEY, "looks_info": info(), "pick_folder": r"D:\Camera", "looks_folders_set": {"echo": "folders"},
    })
    page.wait_for_selector("#look-folders li")
    page.click("#look-add")
    page.wait_for_function("1")  # let the promise chain run
    sent = calls(page, "looks_folders_set")
    assert sent and sent[0]["folders"][-1] == r"D:\Camera", sent
    page.errors.clear()  # the echo stub returns a list, not a full info object
    close_page(page)


if __name__ == "__main__":
    run([
        test_nav_shows_one_section,
        test_key_is_checked_then_saved,
        test_bad_key_shows_plain_words,
        test_get_key_and_remove,
        test_nothing_is_turned_on_before_consent,
        test_turn_off_and_delete_needs_two_clicks,
        test_no_key_points_to_describing,
        test_paused_at_the_daily_limit_says_so,
        test_look_folders_add_and_remove,
    ])
