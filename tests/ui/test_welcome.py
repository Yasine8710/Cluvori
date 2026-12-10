"""First start: four steps, key optional, photos skipped without a key, try the shortcut, finish.

Run: python tests/ui/test_welcome.py
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from harness import calls, close_page, open_page, run  # noqa: E402

INFO = {"enabled": False, "running": False, "done": 0, "total": 0, "described": 0, "skipped": 0, "paused_until": 0,
        "reason": "", "folders": [r"C:\u\Pictures"], "pending": 85, "days": 1, "key": True}


def base_responses(**kw):
    r = {"names_status": {"scanning": True, "files": 12400, "about": 0}, "key_status": {"set": False, "tail": "", "model": "m"},
         "looks_info": INFO}
    r.update(kw)
    return r


def test_skip_everything_and_finish(browser, base):
    page = open_page(browser, base, "welcome.html", base_responses())
    assert page.locator("[data-step='0']").is_visible()
    assert "Reading your files" in page.inner_text("#w-reading")
    page.click("#w-next")
    assert page.locator("[data-step='1']").is_visible()
    assert page.inner_text("#w-next") == "Skip"
    page.click("#w-next")
    assert page.locator("[data-step='3']").is_visible(), "no key: the photo step is skipped"
    page.evaluate("__emit('search-opened', null)")
    assert "It works" in page.inner_text("#w-try")
    page.uncheck("#w-autostart")
    page.click("#w-next")
    assert calls(page, "onboarding_done") == [{"startWithWindows": False}]
    assert calls(page, "looks_enable") == [], "photos never turned on by skipping"
    close_page(page)


def test_with_a_key_the_photo_step_asks_and_turns_on_only_on_click(browser, base):
    page = open_page(browser, base, "welcome.html", base_responses(key_save={"set": True, "tail": "abcd", "model": "m"}, looks_enable=INFO))
    page.click("#w-next")
    page.fill("#w-key", "AIza-real")
    page.click("#w-key-save")
    page.wait_for_selector("#w-key-msg.good")
    assert page.inner_text("#w-next") == "Next"
    page.click("#w-next")
    assert page.locator("[data-step='2']").is_visible()
    page.wait_for_selector("#w-look-estimate:not(:empty)")
    assert "85 photos and videos" in page.inner_text("#w-look-estimate")
    assert calls(page, "looks_enable") == []
    page.click("#w-look-on")
    page.wait_for_selector("#w-look-msg.good")
    assert calls(page, "looks_enable") == [{"on": True}]
    close_page(page)


if __name__ == "__main__":
    run([test_skip_everything_and_finish, test_with_a_key_the_photo_step_asks_and_turns_on_only_on_click])
