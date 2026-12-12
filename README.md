<div align="center">

<img src="assets/cluvori.gif" alt="Cluvori by Teko" width="700">

**Find any file on your PC in seconds. Just say what you remember.**

</div>

> **[Download the latest installer](../../releases/latest)** (about 3.5 MB). Windows 10 and 11, 64-bit.

---

## What is Cluvori?

Cluvori is a search bar for your whole computer.

Tap **Ctrl twice**, from anywhere. A search bar opens. Type what you remember. Cluvori finds the file.

<img src="assets/screens/name-search.png" alt="Searching for resume finds Résumé 2025.pdf" width="600">

## Three ways to search

| You type | Cluvori finds | Needs |
| --- | --- | --- |
| **The file name**, even part of it, with a typo | `resume` → *Résumé 2025.pdf* | nothing |
| **What the file says** | `30 day notice` → *agreement.pdf* | nothing |
| **A sentence describing it** | "the photo of the cat on the red sofa from last summer" → *IMG_4821.jpg* | a Gemini key |

Name and content search run on your PC, as you type, with no internet.

A described search sends your sentence to Google Gemini once. Gemini turns it into a search: words for the name, words for the text, words for the look, a file type, a date range. Cluvori shows what it understood as chips you can remove.

<img src="assets/screens/described-search.png" alt="A described search with removable chips" width="600">

### Photos and videos

To find a picture by what is in it, Cluvori needs a short description of each one. That is **look mode**, and it is off until you turn it on. It sends a small copy of each photo, or 3 to 9 frames of each video in one image (more for longer videos), to Gemini once and keeps only the text description on your PC. The description is sent back once more, as text, to make a small meaning vector (about 256 bytes), so "puppy" finds a photo described as "a dog".

<img src="assets/screens/photo-consent.png" alt="The look mode consent screen" width="600">

<img src="assets/screens/photo-grid.png" alt="Photo results as a grid" width="600">

## Speed

Measured on the owner's PC (about 22,000 files in the searched folders):

| | |
| --- | --- |
| Open the bar | about 0.4 s |
| Name search, per keystroke (30,000 names) | 20 ms worst case |
| Content search with snippets (1,600 documents) | under 35 ms |
| First walk of all folders | 0.6-0.7 s |
| Memory while the bar is closed | about 30 MB |
| CPU when idle | 0 % |

The bar is built when you open it and closed for good when you close it, so Cluvori holds almost no memory between searches.

## Privacy

- File names, paths and text never leave your PC.
- A described search sends only the sentence you typed, today's date and your language.
- Look mode sends a 512 px copy of each photo, without location or camera data. Never the file name, the folder or the original.
- **With a free Gemini key, Google may use what you send to improve its products, and people at Google may read it.** Use a paid key, or leave look mode off, for photos you want private.
- Your key is kept in Windows Credential Manager, never in a file.
- The log has only counts, timings and error kinds. No names, paths or searches.
- Settings > **Delete index** wipes everything Cluvori stored. Settings > **Delete descriptions** wipes look mode's results.

## What it does not do (yet)

- **Scanned PDFs and photos of text** are not read. There is no OCR.
- **Cloud-only files** (OneDrive "online only") are found by name, but never downloaded to read them.
- Content search reads `.txt .md .csv .json .log .xml .html .docx .xlsx .pptx .pdf`. Other formats are found by name only.
- Without a Gemini key, described search and look mode are off. Name and content search work fully.
- The free Gemini tier allows a limited number of requests per day, so describing a large photo library takes days. Cluvori spreads the work out and pauses when the limit is reached.
- Windows only.

## Shortcut

The default is **tap Ctrl twice**. You can change it in Settings to tap Shift or Alt twice, or record any key combination. Cluvori stays quiet while a full-screen game or video is playing.

## Install

1. Download `Cluvori_x.y.z_x64-setup.exe` from [Releases](../../releases/latest).
2. Run it. It installs for your user only and needs no admin rights.
3. The installer is not code-signed yet, so Windows may show **"Windows protected your PC"**. Click **More info**, then **Run anyway**. The release notes give the file's SHA-256 if you want to check it first (`Get-FileHash` in PowerShell).
4. Tap **Ctrl twice**. The first start walks your folders (a few seconds) and asks a few questions; the Gemini key is optional.

Uninstall from Windows Settings > Apps. Tick "Delete the application data" to also remove the index, settings and the saved key.

## Build from source

You need Rust (stable), Python 3 with Playwright (for the UI tests) and Node (for the Tauri CLI).

```powershell
# the gate: format, clippy, all Rust tests, all UI tests
powershell -File scripts/check.ps1

# run the app
cd src
cargo run -p cluvori

# build the installer
cd src/app
npx @tauri-apps/cli@2 build
```

Project rules are in [AGENTS.md](AGENTS.md). The product spec is [knowledge/spec.md](knowledge/spec.md) and the design is [knowledge/architecture.md](knowledge/architecture.md). Checks that need a real desktop are in [tests/live-checklist.md](tests/live-checklist.md).

## What is "by Teko"?

**Teko** is a desktop app I am building. It finds your files, shows you how to do things on your PC, and much more.

Teko is not ready yet. So instead of making you wait, Cluvori ships one of Teko's features, file search, on its own, so you can use it today.

## License

MIT. See [LICENSE](LICENSE).
