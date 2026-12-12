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


GENERAL = {"shortcut": "double-ctrl", "ignore_fullscreen": True, "start_with_windows": False, "content_search": True,
           "folders": [r"C:\u\Desktop", r"C:\u\Documents"], "exclusions": ["node_modules", ".git"],
           "version": "0.1.0", "files": 22329, "documents": 1569, "described": 0}


def with_general(**extra):
    r = {"key_status": NO_KEY, "looks_info": info(key=False), "settings_get": GENERAL, "shortcut_status": {"value": "double-ctrl", "problem": None}}
    r.update(extra)
    return r


def test_shortcut_presets_and_problem(browser, base):
    page = open_page(browser, base, "settings.html#general", with_general(
        shortcut_set={"echo": "value"},
        shortcut_status={"value": "double-ctrl", "problem": "Listary also opens when you tap Ctrl twice. Tap Shift twice for Cluvori instead?"},
    ))
    page.wait_for_selector("input[value=double-ctrl]:checked")
    assert "Listary" in page.inner_text("#sc-problem")
    page.check("input[value=double-shift]")
    page.wait_for_selector("#sc-msg.good")
    assert calls(page, "shortcut_set") == [{"value": "double-shift"}]
    close_page(page)


def test_record_own_shortcut_and_refusal(browser, base):
    page = open_page(browser, base, "settings.html#general", with_general(
        shortcut_set={"reject": "Alt+Tab is needed for typing or by Windows. Choose another."},
    ))
    page.wait_for_selector("input[value=double-ctrl]:checked")
    page.click("#sc-record")
    page.keyboard.press("Control")  # modifiers alone are not a shortcut
    assert calls(page, "shortcut_set") == []
    page.keyboard.press("Control+Shift+KeyF")
    page.wait_for_selector("#sc-msg.bad")
    assert calls(page, "shortcut_set") == [{"value": "Ctrl+Shift+F"}]
    assert "Choose another" in page.inner_text("#sc-msg")
    assert page.is_checked("input[value=double-ctrl]"), "the old shortcut stays selected"
    page.errors.clear()
    close_page(page)


def test_switches_folders_exclusions_and_data(browser, base):
    page = open_page(browser, base, "settings.html#general", with_general(
        settings_set=GENERAL, folders_set=GENERAL, exclusions_set=GENERAL, index_delete=GENERAL,
        pick_folder=r"D:\Work",
    ))
    page.wait_for_selector("input[value=double-ctrl]:checked")
    page.click("#opt-autostart")  # the stub answers 'off', so the box shows what the app says
    assert calls(page, "settings_set") == [{"set": {"start_with_windows": True}}]
    page.click("a[data-section=folders]")
    page.wait_for_selector("#folders-list li")
    page.click("#folders-list li >> nth=0 >> button")
    assert calls(page, "folders_set")[0] == {"folders": [r"C:\u\Documents"]}
    page.click("#folders-add")
    page.wait_for_function("1")
    assert calls(page, "folders_set")[-1]["folders"][-1] == r"D:\Work"
    page.fill("#exclusions", "node_modules\n\n  Renders  \n")
    page.click("#exclusions-save")
    assert calls(page, "exclusions_set") == [{"exclusions": ["node_modules", "Renders"]}]
    page.click("a[data-section=data]")
    page.wait_for_selector("#data:not([hidden])")
    want = page.evaluate("(1569).toLocaleString()")
    assert want in page.inner_text("#data-counts")
    page.click("#data-delete")
    assert calls(page, "index_delete") == []
    page.click("#data-delete")
    assert len(calls(page, "index_delete")) == 1
    close_page(page)


def test_about_links_to_teko_and_repo(browser, base):
    page = open_page(browser, base, "settings.html#about", with_general())
    page.wait_for_function("1")
    assert "by Teko" in page.inner_text("#about")
    page.click("#about-teko")
    page.click("#about-repo")
    assert calls(page, "open_link") == [{"which": "teko"}, {"which": "repo"}]
    close_page(page)


def test_update_check_offers_download_when_newer(browser, base):
    page = open_page(browser, base, "settings.html#about", with_general(update_check={"message": "Cluvori 0.2.0 is out. You have 0.1.0.", "newer": True}))
    page.click("#about-update")
    page.wait_for_selector("#about-update-msg button")
    page.click("#about-update-msg button")
    assert calls(page, "open_link") == [{"which": "releases"}]
    close_page(page)


def test_motion_saves_and_applies_everywhere(browser, base):
    calm = dict(GENERAL, motion="calm")
    page = open_page(browser, base, "settings.html#appearance", with_general(settings_set=calm, appearance_get={"motion": "full"}))
    page.wait_for_selector("input[name=motion][value=full]:checked")
    page.check("input[name=motion][value=calm]")
    page.wait_for_selector("#saved.show")
    assert calls(page, "settings_set") == [{"set": {"motion": "calm"}}]
    assert page.evaluate("document.documentElement.dataset.motion") == "calm"
    assert "no bounces" in page.inner_text("#motion-hint")
    x = page.evaluate("getComputedStyle(document.querySelector('.seg-ind')).getPropertyValue('--x')")
    assert x.strip() == "66px", x
    # Another window changed it: the app's event reaches this one too.
    page.evaluate("__emit('appearance', {motion: 'off'})")
    assert page.evaluate("document.documentElement.dataset.motion") == "off"
    close_page(page)


def test_rail_highlight_follows_the_section(browser, base):
    page = open_page(browser, base, "settings.html#general", with_general())
    page.click("a[data-section=data]")
    page.wait_for_function("!document.getElementById('data').hidden")
    y = page.evaluate("getComputedStyle(document.querySelector('.nav-ind')).getPropertyValue('--y')")
    top = page.evaluate("document.querySelector('a[data-section=data]').offsetTop")
    assert y.strip() == f"{top}px", (y, top)
    assert page.evaluate("document.getElementById('data').classList.contains('enter')")
    close_page(page)


def test_find_a_setting_jumps_and_marks(browser, base):
    page = open_page(browser, base, "settings.html#about", with_general())
    page.fill("#find", "never look")
    page.wait_for_function("!document.getElementById('folders').hidden")
    assert page.locator("#folders .card.hit").count() == 1
    page.fill("#find", "start with windows")
    page.wait_for_function("!document.getElementById('general').hidden")
    page.fill("#find", "zzzz no such thing")
    assert not page.locator("#general").is_hidden()
    close_page(page)


THEMES = ["sun", "night", "paper", "moss", "tide", "ember"]
# Text and the backgrounds it sits on (hints on cards, meta on a selected row, a primary button).
PAIRS = [("--ink", "--paper"), ("--ink-2", "--cream"), ("--ink-3", "--cream"), ("--ink-3", "--paper"),
         ("--ink-3", "--sun-soft"), ("--ink-2", "--sun-soft"), ("--on-sun", "--sun")]


def contrast(a, b):
    def lum(h):
        c = [int(h.lstrip("#")[i:i + 2], 16) / 255 for i in (0, 2, 4)]
        c = [x / 12.92 if x <= 0.03928 else ((x + 0.055) / 1.055) ** 2.4 for x in c]
        return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    hi, lo = sorted([lum(a), lum(b)], reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def test_every_theme_keeps_text_readable(browser, base):
    for scheme in ["light", "dark"]:
        page = open_page(browser, base, "settings.html#appearance", with_general(), scheme=scheme)
        for t in THEMES:
            page.evaluate(f"document.documentElement.dataset.theme = '{t}'")
            css = page.evaluate("(names) => names.map((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim())",
                                sorted({n for p in PAIRS for n in p}))
            v = dict(zip(sorted({n for p in PAIRS for n in p}), css))
            for fg, bg in PAIRS:
                r = contrast(v[fg], v[bg])
                assert r >= 4.5, f"{t} ({scheme}): {fg} {v[fg]} on {bg} {v[bg]} is {r:.2f}:1"
        close_page(page)


def test_theme_saves_applies_and_cards_wear_their_own(browser, base):
    moss = dict(GENERAL, theme="moss")
    page = open_page(browser, base, "settings.html#appearance", with_general(settings_set=moss, appearance_get={"motion": "full", "theme": "sun"}))
    page.wait_for_selector("input[name=theme][value=sun]:checked")
    assert page.evaluate("document.documentElement.dataset.theme") == "sun"
    page.check("input[name=theme][value=moss]")
    page.wait_for_selector("#saved.show")
    assert calls(page, "settings_set") == [{"set": {"theme": "moss"}}]
    # The cross-fade sets the theme once the old frame is captured, a moment later. A selector
    # wait, since a polled function needs eval, which the app's CSP blocks.
    page.wait_for_selector("html[data-theme=moss]", state="attached")
    sun = "(s) => getComputedStyle(document.querySelector(s)).getPropertyValue('--sun').trim()"
    assert page.evaluate(sun, "html") == "#2f7d4f"
    assert page.evaluate(sun, ".theme-card[data-theme=sun] .tc-dot") == "#fcc000", "the Sun card keeps Sun colours"
    page.evaluate("__emit('appearance', {motion: 'full', theme: 'ember'})")
    page.wait_for_selector("html[data-theme=ember]", state="attached")
    close_page(page)


def test_search_bar_style_choice(browser, base):
    lens = dict(GENERAL, bar="lens")
    page = open_page(browser, base, "settings.html#appearance", with_general(settings_set=lens))
    page.wait_for_selector("input[name=bar][value=capsule]:checked")
    page.check("input[name=bar][value=lens]")
    page.wait_for_selector("#saved.show")
    assert calls(page, "settings_set") == [{"set": {"bar": "lens"}}]
    assert "preview" in page.inner_text("#bar-hint")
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
        test_shortcut_presets_and_problem,
        test_record_own_shortcut_and_refusal,
        test_switches_folders_exclusions_and_data,
        test_about_links_to_teko_and_repo,
        test_update_check_offers_download_when_newer,
        test_motion_saves_and_applies_everywhere,
        test_rail_highlight_follows_the_section,
        test_find_a_setting_jumps_and_marks,
        test_every_theme_keeps_text_readable,
        test_theme_saves_applies_and_cards_wear_their_own,
        test_search_bar_style_choice,
    ])
