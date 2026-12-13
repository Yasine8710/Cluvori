"""The search bar: typing searches, rows render, keys act on the selected row, states show.

Run: python tests/ui/test_search.py
"""
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from harness import calls, close_page, open_page, run  # noqa: E402

NOW = 1_800_000_000


def found(rows, **kw):
    base = {"rows": rows, "ms": 1, "recent": False, "scanning": False, "files": 3, "about": 3}
    base.update(kw)
    return base


ROWS = [
    {"path": r"C:\u\Documents\résumé.pdf", "name": "résumé.pdf", "place": "Documents", "ext": "pdf",
     "size": 2048, "mtime": NOW, "why": "name", "cloud": False},
    {"path": r"C:\u\Desktop\resume-old.docx", "name": "resume-old.docx", "place": "Desktop", "ext": "docx",
     "size": 3_500_000, "mtime": NOW - 86400 * 400, "why": "name", "cloud": True},
]


def test_typing_searches_and_marks_the_match(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {"pdf": "", "docx": ""}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    assert page.locator(".row").count() == 2
    assert page.locator(".row").first.locator("mark").inner_text() == "résumé", "accent-insensitive highlight"
    assert {"text": "resume"} in calls(page, "search")
    assert page.locator(".row").first.get_attribute("aria-selected") == "true"
    close_page(page)


def test_keys_open_reveal_copy_and_move(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    page.keyboard.press("ArrowDown")
    assert page.locator(".row").nth(1).get_attribute("aria-selected") == "true"
    assert "Online only" in page.locator(".row").nth(1).inner_text()
    page.keyboard.press("Control+c")
    page.keyboard.press("Control+Enter")
    wait_hidden(page, 1)
    reopen(page)
    page.keyboard.press("Enter")
    acts = calls(page, "result_act")
    assert acts == [
        {"path": ROWS[1]["path"], "action": "copy"},
        {"path": ROWS[1]["path"], "action": "reveal"},
        {"path": ROWS[0]["path"], "action": "open"},
    ], acts
    wait_hidden(page, 2)  # reveal and open close the bar; copy does not
    reopen(page)
    page.keyboard.press("Escape")
    wait_hidden(page, 3)
    close_page(page)


def wait_hidden(page, times):
    """The close animation ran to its end and asked the backend to hide the window."""
    page.wait_for_selector("#bar.closed", state="attached")
    assert len(calls(page, "search_hide")) == times


def reopen(page):
    page.evaluate("__emit('search-open')")
    page.wait_for_selector(".row")


def test_open_pops_the_owl_then_stretches_and_close_folds_back(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}})
    page.evaluate("__emit('search-close')")
    wait_hidden(page, 1)
    page.evaluate("__emit('search-open')")
    assert "pop" in page.get_attribute("#bar", "class"), "the owl pill comes first"
    page.wait_for_selector("#bar.open")
    page.fill("#q", "resume")
    page.wait_for_selector(".results.enter .row")
    page.keyboard.press("ArrowDown")
    assert not page.locator(".results.enter").count(), "moving the selection does not replay the slide-in"
    page.keyboard.press("Escape")
    assert "fold" in page.get_attribute("#bar", "class")
    assert len(calls(page, "search_hide")) == 1, "the window stays until the close has played"
    page.keyboard.press("Escape")  # a second Escape during the close does not hide twice
    wait_hidden(page, 2)
    close_page(page)


def test_tabs_split_documents_and_pictures_only_when_mixed(browser, base):
    page = open_page(browser, base, "search.html", {"search": found([pic(1), pic(2), pic(3)] + ROWS), "icons": {}, "thumbs": {}})
    page.fill("#q", "x")
    page.wait_for_selector(".row")
    assert page.locator(".tab").all_inner_texts() == ["All 5", "Documents 2", "Photos and videos 3"]
    page.click(".tab >> nth=2")
    page.wait_for_selector(".results.grid")
    assert page.locator(".row").count() == 3
    page.click(".tab >> nth=1")
    assert page.locator(".row").count() == 2 and not page.locator(".results.grid").count()
    page.keyboard.press("Enter")
    assert calls(page, "result_act")[-1]["path"] == ROWS[0]["path"], "Enter acts on the shown tab's row"
    close_page(page)

    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    assert page.locator("#tabs").is_hidden(), "documents only: no tabs"
    close_page(page)


def test_ctrl_c_with_text_selected_copies_text_not_path(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    page.keyboard.press("Control+a")
    page.keyboard.press("Control+c")
    assert calls(page, "result_act") == []
    close_page(page)


def test_states_reading_nothing_and_recent(browser, base):
    page = open_page(browser, base, "search.html", {"search": found([], scanning=True, files=12400, about=27000), "icons": {}})
    page.fill("#q", "x")
    page.wait_for_function("document.getElementById('status').textContent.includes('Reading')")
    want = page.evaluate("`${(12400).toLocaleString()} of about ${(27000).toLocaleString()}`")
    assert want in page.inner_text("#status"), page.inner_text("#status")
    close_page(page)

    page = open_page(browser, base, "search.html", {"search": found([]), "icons": {}})
    page.fill("#q", "zzzz")
    page.wait_for_function("document.getElementById('status').textContent.includes('Nothing found')")
    close_page(page)

    page = open_page(browser, base, "search.html", {"search": found(ROWS[:1], recent=True), "icons": {}})
    page.wait_for_selector(".row")
    assert "Recent files" in page.inner_text("#status")
    close_page(page)


def test_moved_file_is_dropped_from_the_list(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}, "result_act": {"reject": "gone"}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    page.keyboard.press("Enter")
    page.wait_for_function("document.querySelectorAll('.row').length === 1")
    assert "moved or deleted" in page.inner_text("#status")
    close_page(page)


def test_names_are_text_not_html(browser, base):
    evil = dict(ROWS[0], name="<img src=x onerror=alert(1)>.pdf")
    page = open_page(browser, base, "search.html", {"search": found([evil]), "icons": {}})
    page.fill("#q", "img")
    page.wait_for_selector(".row")
    assert page.locator(".row img").count() == 1, "only the icon, no injected image"
    close_page(page)


def test_content_rows_show_a_marked_snippet(browser, base):
    row = dict(ROWS[0], name="agreement.pdf", why="content", snippet="…may end this agreement with a 30 day notice in writing…")
    page = open_page(browser, base, "search.html", {"search": found([row]), "icons": {}})
    page.fill("#q", "30 day notice")
    page.wait_for_selector(".snippet")
    marks = page.locator(".snippet mark").all_inner_texts()
    assert marks == ["30", "day", "notice"], marks
    assert "Text inside matches" in page.locator(".row").first.inner_text()
    close_page(page)


DESCRIBED = {
    "rows": [dict(ROWS[0], name="Facture_mars.pdf", why="name")],
    "query": {"kinds": ["pdf"], "after": 1772323200, "before": 1775001600, "name_terms": ["facture"]},
    "chips": [
        {"field": "kinds", "value": "pdf", "label": "PDF"},
        {"field": "dates", "value": "", "label": "Mar 2026"},
    ],
    "ms": 700, "recent": False, "scanning": False, "files": 3, "about": 3, "note": None,
}


def test_description_asks_once_after_idle_and_shows_chips(browser, base):
    page = open_page(browser, base, "search.html", {
        "search": found(ROWS), "icons": {}, "wants_describe": True, "describe": DESCRIBED,
        "search_without": found(ROWS),
    })
    page.fill("#q", "la facture de mars en pdf")
    page.wait_for_selector(".chip")
    labels = [t.replace("×", "").strip() for t in page.locator(".chip").all_text_contents()]
    assert labels == ["PDF", "Mar 2026"], labels
    assert len(calls(page, "describe")) == 1
    assert calls(page, "describe")[0]["text"] == "la facture de mars en pdf"
    page.click(".chip >> nth=1")
    page.wait_for_function("document.querySelectorAll('.chip').length === 0")
    sent = calls(page, "search_without")[0]
    assert (sent["field"], sent["value"]) == ("dates", "")
    assert sent["query"]["kinds"] == ["pdf"], "the page sends the query back for re-validation"
    close_page(page)


def test_enter_on_a_fresh_description_asks_instead_of_opening(browser, base):
    page = open_page(browser, base, "search.html", {
        "search": found(ROWS), "icons": {}, "wants_describe": True, "describe": DESCRIBED,
    })
    page.fill("#q", "photos from last summer")
    page.wait_for_selector(".row")
    page.keyboard.press("Enter")
    page.wait_for_selector(".chip")
    assert calls(page, "result_act") == []
    assert len(calls(page, "describe")) == 1
    close_page(page)


def test_page_asks_to_be_shown_once_it_listens(browser, base):
    # The bar is made for each open (low idle RAM): the backend shows it on this call only.
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}})
    page.wait_for_timeout(200)
    assert len(calls(page, "search_ready")) == 1
    assert "search-open" in page.evaluate("Object.keys(window.__handlers)")
    close_page(page)


def test_plain_names_never_ask(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "icons": {}, "wants_describe": False})
    page.fill("#q", "budget")
    page.wait_for_timeout(900)
    assert calls(page, "describe") == []
    close_page(page)


def test_ai_failure_keeps_rows_and_says_why(browser, base):
    note = "Gemini is busy right now. Try again in a moment. Showing plain matches."
    page = open_page(browser, base, "search.html", {
        "search": found(ROWS), "icons": {}, "wants_describe": True, "describe": dict(found(ROWS), note=note),
    })
    page.fill("#q", "the contract from last year")
    page.wait_for_selector(".note")  # string predicates that poll are blocked by the CSP
    assert "busy" in page.inner_text("#status")
    assert page.locator(".row").count() == 2
    close_page(page)


def pic(i, **kw):
    r = {"path": rf"C:\u\Pictures\IMG_{i}.jpg", "name": f"IMG_{i}.jpg", "place": "Pictures", "ext": "jpg",
         "size": 2_000_000, "mtime": NOW, "why": "look", "cloud": False, "snippet": None,
         "caption": None, "visual": True}
    r.update(kw)
    return r


def test_pictures_show_as_a_grid_with_thumbnails_and_captions(browser, base):
    rows = [pic(1, caption="A grey cat sleeping on a red sofa."), pic(2), pic(3), ROWS[0]]
    tiny = "data:image/gif;base64,R0lGODlhAQABAAAAACw="
    page = open_page(browser, base, "search.html", {
        "search": found(rows), "icons": {}, "thumbs": {rows[0]["path"]: tiny},
    })
    page.fill("#q", "cat sofa")
    page.wait_for_selector(".results.grid")
    page.wait_for_selector(".icon.thumb")
    assert calls(page, "thumbs")[0]["paths"] == [r["path"] for r in rows[:3]], "only pictures"
    cap = page.locator(".row").first.locator(".caption")
    assert cap.locator("mark").all_inner_texts() == ["cat", "sofa"]
    page.keyboard.press("ArrowRight")
    assert page.locator(".row").nth(1).get_attribute("aria-selected") == "true"
    close_page(page)


def test_mostly_documents_stay_a_list(browser, base):
    page = open_page(browser, base, "search.html", {"search": found([pic(1)] + ROWS), "icons": {}, "thumbs": {}})
    page.fill("#q", "x")
    page.wait_for_selector(".row")
    assert not page.locator(".results.grid").count()
    close_page(page)


def follow_resize(page):
    """Plays the window: applies each height the page asks for until it stops asking."""
    for _ in range(10):
        asked = calls(page, "search_resize")
        h = asked[-1]["height"] if asked else 0
        if not h or page.viewport_size["height"] == h:
            return
        page.set_viewport_size({"width": 720, "height": h})
        page.wait_for_timeout(60)


def test_many_rows_grow_the_window_and_none_is_cut(browser, base):
    rows = [dict(ROWS[0], path=rf"C:\u\Documents\resume{i}.pdf", name=f"resume{i}.pdf") for i in range(12)]
    page = open_page(browser, base, "search.html", {"search": found(rows), "icons": {}})
    page.set_viewport_size({"width": 720, "height": 80})  # the window after an empty bar
    page.wait_for_timeout(60)
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    follow_resize(page)
    assert page.viewport_size["height"] > 300, "the window grows with the rows"
    status = page.locator("#status").bounding_box()
    assert status["y"] + status["height"] <= page.viewport_size["height"], "footer is inside the window"
    last = page.locator(".row").last
    last.scroll_into_view_if_needed()
    box, lst = last.bounding_box(), page.locator("#results").bounding_box()
    assert box["y"] + box["height"] <= lst["y"] + lst["height"] + 1, "last row reachable, not cut"
    close_page(page)


def test_lens_previews_the_selected_file_and_tab_hides_it(browser, base):
    rows = [dict(ROWS[0], why="content", snippet="Experience: <b>Rust</b> and Flutter, five years."), ROWS[1]]
    page = open_page(browser, base, "search.html", {
        "search": found(rows), "result_act": None,
        "appearance_get": {"motion": "full", "theme": "sun", "bar": "lens"},
    })
    page.wait_for_selector("html[data-bar=lens]", state="attached")
    page.fill("#q", "rust")
    page.wait_for_selector("#pane:not([hidden]) .pv-name")
    assert page.inner_text("#pane .pv-name") == "résumé.pdf"
    inside = page.inner_text("#pane .pv-inside")
    assert "inside" in inside.lower() and "<b>Rust</b>" in inside, "snippet shown as text, with the match marked"
    assert page.locator("#pane .pv-inside mark").first.inner_text() == "Rust"
    assert page.inner_text("#pane .pv-path") == r"C:\u\Documents"
    page.keyboard.press("ArrowDown")
    page.wait_for_selector("#pane .pv-name >> text=resume-old.docx")
    assert "Online only" in page.inner_text("#pane")
    page.keyboard.press("Tab")
    page.wait_for_selector("#pane[hidden]", state="attached")
    assert "Tab shows the preview" in page.inner_text("#status")
    assert page.evaluate("document.activeElement.id") == "q", "Tab toggles the pane, focus stays in the box"
    page.keyboard.press("Tab")
    page.wait_for_selector("#pane:not([hidden])")
    page.click("#pane .pv-btn >> text=Copy path")
    assert calls(page, "result_act") == [{"path": rows[1]["path"], "action": "copy"}]
    close_page(page)


def test_capsule_has_no_pane(browser, base):
    page = open_page(browser, base, "search.html", {"search": found(ROWS), "appearance_get": {"motion": "full", "theme": "sun", "bar": "capsule"}})
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    assert page.locator("#pane").is_hidden()
    page.keyboard.press("Tab")
    assert page.locator("#pane").is_hidden()
    close_page(page)


def test_new_rows_grow_the_card_instead_of_flashing_it_full(browser, base):
    """#75: the card jumped to full height while the rows were still fading in: an empty white
    block for a frame. It now starts at its old height and grows with the rows."""
    rows = [dict(ROWS[0], path=rf"C:\u\Documents\resume{i}.pdf", name=f"resume{i}.pdf") for i in range(8)]
    page = open_page(browser, base, "search.html", {"search": found([]), "icons": {}})
    page.emulate_media(reduced_motion="no-preference")  # the grow is skipped for reduced motion
    page.evaluate(f"__responses.search = {json.dumps(found(rows))}")
    before = page.evaluate("""() => {
      const bar = document.getElementById('bar');
      window.__firstH = null;
      new MutationObserver(() => { if (window.__firstH === null && document.querySelector('.row'))
        window.__firstH = bar.getBoundingClientRect().height; })
        .observe(document.getElementById('results'), { childList: true });
      return bar.getBoundingClientRect().height;
    }""")
    page.fill("#q", "resume")
    page.wait_for_selector(".row")
    first = page.evaluate("window.__firstH")
    assert first <= before + 2, f"card starts at its old height ({before}), not full ({first})"
    page.wait_for_timeout(500)
    after = page.evaluate("document.getElementById('bar').getBoundingClientRect().height")
    assert after > before + 150, f"card grew to fit the rows ({before} -> {after})"
    assert page.evaluate("document.getElementById('bar').style.height") == "", "height handed back to the layout"
    close_page(page)


def test_typing_on_keeps_rows_already_shown_instead_of_blanking_them(browser, base):
    """#75: each keystroke replayed the slide-in on every row, so the card went blank and refilled
    as the person typed. Rows already on screen now stay; only new ones slide in."""
    page = open_page(browser, base, "search.html", {"search": found(ROWS[:1]), "icons": {}})
    page.emulate_media(reduced_motion="no-preference")
    page.fill("#q", "res")
    page.wait_for_selector(".row")
    page.wait_for_timeout(400)
    page.evaluate(f"__responses.search = {json.dumps(found(ROWS))}")
    page.evaluate("""() => {
      window.__seen = null;
      new MutationObserver(() => { if (window.__seen === null && document.querySelectorAll('.row').length === 2)
        window.__seen = [...document.querySelectorAll('.row')].map((r) => getComputedStyle(r).opacity); })
        .observe(document.getElementById('results'), { childList: true });
    }""")
    page.keyboard.type("u")
    page.wait_for_selector(".row >> nth=1")
    seen = page.evaluate("window.__seen")
    assert seen[0] == "1", f"the row already shown stays visible ({seen})"
    assert seen[1] == "0", f"the new row slides in ({seen})"
    close_page(page)


if __name__ == "__main__":
    run([
        test_typing_on_keeps_rows_already_shown_instead_of_blanking_them,
        test_new_rows_grow_the_card_instead_of_flashing_it_full,
        test_typing_searches_and_marks_the_match,
        test_keys_open_reveal_copy_and_move,
        test_ctrl_c_with_text_selected_copies_text_not_path,
        test_states_reading_nothing_and_recent,
        test_moved_file_is_dropped_from_the_list,
        test_names_are_text_not_html,
        test_content_rows_show_a_marked_snippet,
        test_description_asks_once_after_idle_and_shows_chips,
        test_enter_on_a_fresh_description_asks_instead_of_opening,
        test_page_asks_to_be_shown_once_it_listens,
        test_plain_names_never_ask,
        test_ai_failure_keeps_rows_and_says_why,
        test_pictures_show_as_a_grid_with_thumbnails_and_captions,
        test_many_rows_grow_the_window_and_none_is_cut,
        test_open_pops_the_owl_then_stretches_and_close_folds_back,
        test_tabs_split_documents_and_pictures_only_when_mixed,
        test_mostly_documents_stay_a_list,
        test_lens_previews_the_selected_file_and_tab_hides_it,
        test_capsule_has_no_pane,
    ])
