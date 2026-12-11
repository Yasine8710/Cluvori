# Cluvori: product spec

Version 0.1 target. Owner: Yassine. Status: approved plan, not built.

## 1. Purpose

Cluvori finds any file on a Windows PC from what the person remembers: part of the name, what the picture or video shows, or what the document says. It is a free, open-source (MIT) Windows tool and the public teaser for Teko: it ships Teko's file search alone, done well, and points people to Teko.

**Success for 0.1**
- A first-time user installs it and finds a file by name in under 1 minute, with no key and no setup.
- Name search: keystroke to results under 50 ms (p95) on 30,000 files.
- The test set (section 9) finds the right file in the top 5 for at least 8 of 10 queries in each mode: name, content, look.
- Idle: no CPU use above 0.1 %, under 60 MB RAM. Background indexing never makes the PC feel slow.
- No photo, file name or file text leaves the PC unless the person turned on the feature that needs it (section 7).

## 2. Users

Everyday Windows users who lost a file: a photo from last summer, the contract they signed, a slide deck from a colleague. Not developers. Plain words, no query syntax to learn, no setting they must understand to start.

## 3. Non-goals (v0.1)

- macOS, Linux, ARM64 builds.
- AI providers other than Gemini. On-device AI models.
- Network drives, cloud-only files (OneDrive placeholders are skipped, not downloaded), other users' folders.
- Audio search (speech in recordings), faces ("photos of Sara"), duplicate finder.
- Editing, moving, renaming or deleting files. Cluvori only finds and opens.
- Accounts, sync, telemetry.

## 4. Flows

### 4.1 First start
1. Welcome card: one sentence, the three ways to search, the privacy line.
2. Cluvori starts reading file names at once (seconds) and file text in the background. Search works immediately on what is ready.
3. Optional card "Search by describing": paste a free Gemini key (Get a free key opens Google AI Studio), checked live. Skip is fine: name and content search work without a key.
4. Optional card "Find photos by what they show": the consent screen (section 7.2). Off unless the person turns it on.
5. Last card: "Press **Ctrl twice** to search from anywhere." A *Try it* box lets the person do it once, and a *Change* link opens the shortcut picker (section 4.4). Tray icon stays.

### 4.2 Search
1. The person taps **Ctrl twice** (or their own shortcut) in any program. The search bar opens at the top centre of the monitor with the pointer, focused, in under 150 ms.
2. Each keystroke searches names and file text locally. Results appear as the person types.
3. If the text reads like a description (a sentence, a date word, a kind word such as "photo" or "pdf") and a key is set, Cluvori asks the AI once what it means, after Enter or 600 ms idle. Local results stay on screen and are replaced when the answer arrives.
4. The AI's reading shows as chips above the results ("Photo", "Summer 2025", "beach"). Each chip can be removed with one click.
5. Up/Down moves. Enter opens. Ctrl+Enter shows in folder. Ctrl+C copies the path. Rows can be dragged out into other apps. Esc closes.
6. Photo and video results show a thumbnail. Each selected row says why it matched (name part, text snippet, or "shows: cat on a red sofa").

### 4.3 States
- **Reading your files:** "Reading files, 12,400 of about 27,000". Searches what is ready. Never "nothing found" while reading.
- **Describing photos:** "Describing photos, 410 of 1,980 (paused until tomorrow: daily limit)". Look search covers what is described so far, and says so.
- **Nothing found:** offers to widen: drop a chip, search all folders, check the spelling.
- **No key / offline / AI busy:** local results only, one plain line, no error dialog.

### 4.4 Shortcut
- **Default: tap Ctrl twice.** One key, no hand stretch. Listary uses the same default because it clashes with almost no app. It does not clash with Teko or Orbit (both use Ctrl+Alt+Space). If Listary itself is running, Cluvori says so once and suggests tapping Shift twice.
- **Changeable** in Settings and on the last onboarding card. Choices:
  - Tap Ctrl twice (default), tap Shift twice, tap Alt twice.
  - Record your own: press any combination (for example Ctrl+Shift+F). Cluvori says at once if Windows or another app already uses it, and refuses keys that would break typing (Ctrl+C, Ctrl+V, Ctrl+Z, Ctrl+X, Ctrl+Alt+Delete).
  - Off: only the tray icon opens search.
- **No accidental opens:** a double tap counts only when Ctrl is pressed and released twice within 0.4 s with no other key in between, so Ctrl+C then Ctrl+V never opens it. It is ignored while a full-screen game or video is in front (on/off in Settings).
- The tray menu *Search* item always works, whatever the shortcut.

## 5. Three ways to search

| Mode | Source | Needs a key | Speed |
|---|---|---|---|
| Name | In-memory list of names, sizes, dates | No | Under 50 ms |
| Content | Text read from documents, stored in a local index | No | Under 100 ms |
| Look | Short descriptions of photos and videos, written by Gemini once and stored locally | Yes, plus consent | Under 100 ms once described; describing runs in the background |

The AI is used for three things, never more: to describe a photo once and turn that description into a meaning vector (look mode), and to turn a sentence into filters plus a meaning vector (each described search; the vector only when pictures have vectors). Searching itself is always local: vectors are compared on the PC.

## 6. What Cluvori reads

- **Folders:** Desktop, Documents, Downloads, Pictures, Videos, Music by default. Add or remove folders in Settings.
- **Skipped always:** hidden and system files, `AppData`, `node_modules`, `.git`, `$Recycle.Bin`, links and junctions (no loops), files over 300 MB for content, folders with over 5,000 files of one kind in one level (render frames, caches). The person can edit the list.
- **Cloud-only files** (OneDrive placeholders) are found by name but never read, so nothing is downloaded.
- **Text read from:** txt, md, csv, json, html, xml, log, docx, xlsx, pptx, PDF text layer. Up to 5 MB of text per file.
- **Look described for:** jpg, jpeg, png, heic, webp, gif, bmp, and videos mp4, mov, mkv, avi, wmv (frames only).

## 7. Privacy

### 7.1 Always
- File names, paths and text never leave the PC. The index lives in `%LocalAppData%\Cluvori` and one button deletes it.
- The described-search call sends the typed sentence, today's date and the locale. Nothing from the file list. With look mode vectors, the same sentence is also sent to Gemini Embedding 2.
- The log never contains file names, paths, typed queries or descriptions; only counts, timings and error kinds.
- The key is stored in Windows Credential Manager, never in a file.

### 7.2 Look mode (opt-in)
Turning it on shows one screen, in plain words:
- "Cluvori sends a small copy of each photo (512 px, without location or camera data) to Google Gemini once, and keeps only the text description on this PC. The description goes back once more, as text, so the photo can be found by meaning."
- "With a free Gemini key, Google may use what you send to improve its products, and people at Google may look at it. Use a paid key, or leave this off, for photos you want kept private." (Source: Gemini API Additional Terms, unpaid services.)
- Which folders are described (default: Pictures and Videos only, not Desktop or Downloads).
- How many photos that is, and about how many days it takes at the free limit.

Buttons: **Turn on**, **Not now**. Turning it off stops sending at once; "Delete descriptions" removes them.

Never sent: file names, paths, folder names, EXIF location, the original file.

## 8. Teko

Teko is mentioned in the README, the About card, and the installer finish page only: "Cluvori is one feature of Teko, a desktop assistant in the works." Link: teko-site-theta.vercel.app. No Teko code is copied: Teko is a reference only.

## 9. Test set

Golden files in `tests/fixtures/` (generated, no personal data) plus the owner's live checklist on a real PC:
- Name: partial words, typos of one letter, accents ("resume" finds "résumé.pdf"), Arabic and French names.
- Content: "the contract with the 30 day notice", "invoice from Orange", a phrase inside an xlsx cell and a pptx slide.
- Look: 50 photos of the owner's choice with known contents ("cat on a sofa", "receipt", "beach at sunset", "screenshot of an error"), 10 videos.
- Described filters: "pdf from last March", "big videos from 2024", "photos I took this summer", in English, French and Arabic.
