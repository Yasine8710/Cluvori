# Cluvori: architecture and plan

How Cluvori is built and in what order. Product rules: `spec.md`. Teko's finder (`teko/knowledge/plans/2026-11-25-finder.md`, `teko/src/crates/teko-win/src/index.rs`) is a reference only; Cluvori code is written fresh.

## 1. Stack

- **Rust + Tauri 2**, Windows 10/11 x64. Same stack as Teko and Pointly, so the owner's tools, gates and installer flow carry over.
- **UI:** plain HTML/CSS/JS in the Tauri webview, no framework. One search window, one settings window, one onboarding window.
- **Storage:** SQLite (rusqlite, bundled) with FTS5 for content and descriptions. Names stay in memory.
- **AI:** Gemini REST API with the person's own key. No SDK.
- **Windows APIs** through the `windows` crate: a low-level keyboard hook (WH_KEYBOARD_LL) for double taps, RegisterHotKey for recorded combos, ReadDirectoryChangesW, IShellItemImageFactory (thumbnails), Credential Manager, ShellExecute / SHOpenFolderAndSelectItems.

## 2. Layout

```
src/
  Cargo.toml                  workspace
  crates/cluvori-core/        pure logic, no OS calls, fully unit-tested
    query.rs                  FindQuery, validation, date clamp, kind -> extensions
    normalize.rs              case, accents, Arabic forms
    names.rs                  in-memory name index
    rank.rs                   scoring and merging of names, content, looks
    extract.rs                docx/xlsx/pptx (zip + xml), plain text, PDF text (lopdf)
    store.rs                  SQLite schema and queries
    tap.rs, shortcut.rs       double-tap detector, combo parsing
    settings.rs, log.rs       settings file, privacy-safe log
  crates/cluvori-win/         Windows-only code
    walk.rs                   folder walk with exclusions
    watch.rs                  file watcher (notify), 2 s batches
    thumb.rs                  shell thumbnails -> 512 px JPEG, video frame sheets
    shell.rs                  open, reveal, copy path, icons
    keys.rs                   Credential Manager
    hook.rs                   low-level keyboard/mouse hook for the double tap
    autostart.rs, folders.rs, power.rs, process.rs
  crates/cluvori-ai/          Gemini REST: find (described search), describe (looks), fake server
  app/                        Tauri app: tray, windows, commands, background jobs
    names.rs                  walk + watcher -> name index
    content.rs                content job
    looks.rs                  look job (queue, batches, quota)
    search.rs, ai.rs          the search commands, tier 0 and tier 1
  ui/                         search.html, settings.html, welcome.html
tests/                        UI harness, live-checklist.md
scripts/check.ps1             the gate: fmt, clippy, tests, UI tests
```

## 3. Data

Location: `%LocalAppData%\Cluvori\`. The installer puts the app in the same folder, so Settings > Delete index empties the database instead of deleting the folder. Uninstall with "Delete the application data" ticked removes the folder and the Gemini key.

- **Names (memory):** path, name, normalised name, extension, size, modified time. About 2 MB for 27,000 files. Rebuilt by a walk at start (Teko measured 420-510 ms for 26,743 files on the owner's PC) and kept fresh by the watcher.
- **`cluvori.db`:**
  - `files(id, path, size, mtime, kind, content_state, look_state)`: one row per file that has text or a look.
  - `content` FTS5 (unicode61 tokenizer over our own folded text; the original text is kept for snippets): extracted text per file.
  - `looks(file_id, caption, tags, text_in_image, model, described_at)` plus a `looks_fts` FTS5 table over caption, tags and text.
  - `look_vecs(file_id, v)`: one meaning vector per described picture, 256 bytes (issue #54).
  - `quota(day, requests, tokens)`: the look job's daily use.
- Change detection: a file is re-read only when size or mtime changed. A file that disappears loses its rows.

## 4. Search pipeline

**Tier 0 (every keystroke, no AI):** normalise the words, match names (substring, then trigram for typos), match `content` and `looks_fts`, merge, rank, return the top 50. Budget: 50 ms p95.

**Tier 1 (described search, needs a key):** one Gemini call with a single declared function:

```
find_files(name_terms[], content_terms[], look_terms[], synonyms[],
           kinds[], extensions[], modified_after, modified_before,
           min_size, max_size, folder_hints[], sort)
```

- The system prompt holds today's date and the locale. `look_terms` are always in English because descriptions are stored in English; `synonyms` carry translations (facture / invoice / فاتورة).
- Validated locally: unknown kinds dropped, future or inverted dates rejected, sizes clamped. The model never writes SQL or paths.
- When tier 0 has good hits for 1-3 plain words with no date or kind words, tier 1 is skipped.
- Budget: 4 s timeout, one call, no retry. Failure keeps tier 0 results and shows a plain note.

**Ranking:** name match (exact word > prefix > substring > typo) + content/look match (FTS5 bm25) + recency + folder prior (Desktop, Downloads, Documents above Music) + a small boost for files the person opened from Cluvori before. Hard filters (dates, kinds, sizes) filter; they do not score.

## 5. Look pipeline (opt-in)

1. **Queue:** pictures and videos in the chosen folders without a current description, newest first.
2. **Thumbnail:** IShellItemImageFactory at 512 px, re-encoded to JPEG, which drops EXIF and location. Videos (issue #55): evenly spaced frames in one 512 px image, 3 in a row up to 1 minute, a 3x2 grid up to 10 minutes, 3x3 beyond; still one image a video, so the cost is the same. The shell thumbnail is the fallback. Measured on the owner's 36 mp4: 1.7 s and 13 KB a video.
3. **Batch:** several thumbnails per request, each tagged with a short id (never the file name). The prompt asks for a JSON array: `{id, caption, tags[], text_in_image, kind}` where kind is photo, screenshot, document, drawing or other. Batching matters because free-tier request limits are low (reports in Dec 2026 range from 20 to 1,500 requests per day by model; measure before choosing).
4. **Quota:** count requests and tokens per day. On 429 or the daily cap, pause until the reset (midnight Pacific) and say so in the status line. Never retry in a loop.
5. **Store:** caption and tags into `looks`. The thumbnail is not kept.
5b. **Meaning vectors (issue #54):** after describing, descriptions without a vector go to Gemini Embedding 2 as text, 50 a request, inside the same daily cap. Each vector is 256 numbers stored as bytes (`look_vecs`, about 256 B a picture, 8 MB at 30k). A described search embeds the sentence in parallel with the filter call; pictures at similarity 0.62 or more, and within 0.06 of the best, join the word matches by rank fusion. Measured on the #52 set in `vector.rs`.
6. **Throttle:** below-normal priority thread, one batch at a time, paused on battery and when the person is searching.

Image tokens depend on the model and `media_resolution` (Gemini 3: LOW 280, MEDIUM 560, HIGH 1120 tokens per image). Start at LOW and raise it only if captions miss objects in the test set.

## 6. Content pipeline

Background, below-normal priority, paused on battery. Order: Documents, Desktop, Downloads, then others. Extractors live in `cluvori-core` and take bytes, so they are unit-tested without files. PDF text layer through lopdf (2.2x faster than pdf-extract on 20 real PDFs, same text); scanned PDFs and text inside pictures without look mode are out of 0.1 (OCR is a later issue).

## 7. Performance budgets

| What | Budget |
|---|---|
| Shortcut to focused bar | 150 ms |
| Keystroke to results (tier 0) | 50 ms p95 at 30k files |
| Described search (tier 1) | Under 1.5 s typical, 4 s timeout |
| First name walk | Under 2 s at 30k files, never blocks UI |
| Idle | 0.0-0.1 % CPU, under 60 MB RAM |
| `cluvori.db` | Under 50 MB at 30k files with content |

## 8. Failure cases

| Case | Behaviour |
|---|---|
| Recorded combo taken by another app | Refused in the picker with a plain message; at start, tray balloon + Settings opens on the shortcut field |
| Double tap not seen (hook removed, admin window in front) | Tray *Search* still works; hook re-installed on next start |
| Index not ready | Search what is ready, show progress |
| Key missing, offline, 429, bad JSON | Tier 0 only, one plain line, log the error kind |
| File moved after indexing | Open fails: drop the row, refresh that folder |
| Locked, long-path, unreadable file | Skip, count it, never crash |
| Watcher overflow | Rescan that folder |
| Description is wrong | Still found by name and content; nothing to fix by hand in 0.1 |

## 9. Testing

- `cluvori-core`: unit tests for query validation, normalisation (accents, Arabic), ranking tables, extractors on fixture bytes, Gemini response parsing.
- `cluvori-win`: temp-folder fixtures (unicode names, hidden files, junction loop, big folder, add/rename/delete while watching).
- AI: a fake Gemini server returning canned function calls, captions, malformed JSON, timeouts and 429. A privacy test asserts outgoing bodies hold no path or file name.
- UI: Playwright harness against the real pages with a fake backend, like Pointly's `tests/ui/harness.py`.
- Live: `tests/live-checklist.md`, run by the owner on a real PC. Tests never send input to the owner's desktop.

## 10. Milestones

| Milestone | Result |
|---|---|
| **M0 Shell** | Tray app, single instance, shortcut opens an empty bar, settings and log, gate script |
| **M1 Names** | Name search works end to end: walk, watch, rank, results, open/reveal/drag |
| **M2 Content** | Text inside documents is searchable, with snippets |
| **M3 Describe** | Key setup and sentence-to-filters with chips |
| **M4 Looks** | Photos and videos searchable by what they show (opt-in, Gemini) |
| **M5 Launch** | Onboarding, settings window, installer, About, live checklist, v0.1.0 release |

Each milestone ends with the gate green and its live checks done by the owner. Issues are filed per milestone on GitHub; one issue per branch and PR.

## 11. Risks and open questions

- **Free-tier limits** may be too low for big photo folders. Batching plus a clear "N days left" message is the plan; issue M4 step 0 measures the real limit with the owner's key first.
- **Free-tier privacy:** Google may use and review content sent through unpaid keys. The consent screen says it plainly; the default photo folders exclude Desktop and Downloads.
- **Caption quality at 512 px / LOW resolution** is unknown until measured on the 50-photo set.
- **Shortcut:** double-tap Ctrl needs a low-level keyboard hook. Windows drops hooks that answer slowly, so the hook only times key-up/down events and posts a message; all work happens elsewhere. To verify in the shortcut issue: whether the hook sees keys while an elevated (admin) window is in front, and how it behaves in games and remote desktop. Recorded combos use RegisterHotKey, whose failure is the conflict signal.
- **Name:** "Cluvori" not trademark-checked.
