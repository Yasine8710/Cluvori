# Live checklist

Run by the owner on a real PC before each milestone closes. Tests never send input to the owner's desktop; these items need a person.

## M0 Shell
- [ ] #2 App starts; tray icon shows the owl; Quit Cluvori ends the process.
- [ ] #3 Tray: left click opens search; right click shows Search, Settings, About Cluvori, Quit Cluvori.
- [ ] #3 Closing Settings does not quit; only Quit does.
- [ ] #3 Start with Windows on (Settings): survives a restart.
- [ ] #3 Idle 5 minutes in Task Manager: cluvori.exe 0.0-0.1 % CPU; note RAM of cluvori.exe and its WebView2 processes.
- [ ] #4 Tap Ctrl twice in Notepad, Explorer, a browser: the bar opens, focused, at the top centre of the monitor with the pointer.
- [ ] #4 Ctrl+C then Ctrl+V, Ctrl+click twice, Ctrl+wheel: the bar does not open.
- [ ] #4 Full-screen video or game in front: double Ctrl does nothing (Settings switch on).
- [ ] #4 Second monitor with a different scale: bar opens there, right size.
- [ ] #4 Record and write here: does double Ctrl work with an admin window (Task Manager) in front? In remote desktop?
- [ ] #4 Set Ctrl+Shift+F in Settings: works; set Alt+Tab: refused with a message.

## M1 Names
- [ ] #6 First start: log line `walk files=... ms=...` under 2000 ms (owner PC 2026-12-10: 22,329 files, 608-696 ms cold, 197 ms warm).
- [ ] #6 OneDrive online-only file is found by name and not downloaded.
- [ ] #8 Rows show Windows file icons; Enter opens; Ctrl+Enter opens Explorer with the file selected; Ctrl+C copies the path.
- [ ] #8 Drag a result into a mail draft or a chat: the file is attached.
- [ ] #8 Empty bar shows recent files.
- [ ] #9 Save a new file to Desktop, search its name after 3 s: found. Delete it: gone. Rename a folder: its files show the new place. (Probe 2026-12-10: add and delete in Downloads applied in 1-3 ms after the 2 s batch.)

## M2 Content
- [ ] #10 First start on a fresh profile: `content_pass` line in the log; PC stays responsive while it runs; laptop on battery: reading pauses. (Owner PC 2026-12-10, release: ~1,584 docs, 1,569 with text, first ~1,475 in under 12 s; killed mid-run and restarted: the last 89 read in 2.7 s, 0 duplicates; cluvori.db 38 MB.)
- [ ] #12 Search a sentence from inside one of your documents (e.g. a phrase in a contract or an invoice): it is in the top 5 with the words marked in a snippet. (Owner index 2026-12-10: content query + 10 snippets 0-13 ms, 32 ms for a one-letter word, now skipped.)

## M3 Describe
- [ ] #13 Settings > Describing: Get a free key opens AI Studio; paste a real key: Ready, model shown; Credential Manager has Cluvori/GeminiKey; settings.json and cluvori.log hold no key.
- [ ] #13 Paste a wrong key: plain message, nothing saved. Wi-Fi off: "could not reach Gemini".
- [ ] #14 With a real key, try and note the chips: "the pdf from last March", "big videos from 2024", "photos I took this summer", "la facture orange de mars", "صور الشهر الماضي". Dates must match the sentence; remove a chip: results widen with no new AI call.
- [ ] #14 Wi-Fi off, type a sentence: plain results stay, one line says Gemini could not be reached.

## M4 Looks
- [ ] #17 A phone photo with location (jpg or heic): its thumbnail (debug dump) has no EXIF; HEIC works if the HEIF extension is installed, else it is skipped and counted. (Owner PC 2026-12-10: png 60/60 thumbnails 36 ms, mp4 35/36 264 ms, about 25 KB each.)
- [ ] #18 Look mode on with a free key: Pictures get described in the background (log `look_pass described=... requests=...`), at most one request every 12 s; at the daily limit the status says paused until tomorrow and no further requests go out. Turn look mode off mid-run: the log shows no request after that.
- [ ] #16 Settings > Photos: Turn on… shows the consent text, folder names and the photo count; Not now sends nothing; Turn on starts describing; Turn off stops; Delete descriptions (two clicks) empties them; Add a folder opens Windows' folder picker.
- [ ] #19 After some photos are described: type what one shows in English ("cat on a sofa"): it is in the top 5 with a "Shows:" line; in French or Arabic with a key, the described search finds it too. Most results pictures: grid with real thumbnails; arrows move; Enter opens. Wi-Fi off: look search still works for described photos.
- [ ] #20 With look mode on: a video of yours is found by what happens in it ("kids playing in the snow"). (Owner PC 2026-12-10: 3-frame sheets made for 35/36 mp4 files, about 1.8 s each, 12 KB; the missing one falls back to the shell frame or is skipped.)
- [ ] #54 Look mode on with a real key, after some photos are described: the log shows `embed_pass embedded=...`; type a sentence that uses other words than the description (a photo described as a dog: "my puppy at the park"): it is in the top 5. The `describe` log line has `vec=1`. Turn look mode off: no embed request after that. Delete descriptions: vectors go too (search by meaning finds nothing until described again).

## M5 Launch
- [ ] #58 Settings: click each section; the highlight slides and the section slides in. Change a switch: "Saved" shows for a moment. Type "never look" in Find a setting: Folders opens with that card marked. Appearance > Motion: Calm, open the bar: no bounce; Off: nothing moves; Full: bounces back. Tab through the page: every control shows a focus ring.
- [ ] #59 Settings > Appearance: pick each of the 6 themes; this window cross-fades, then open the bar and the welcome screen (delete onboarded in settings.json to see it): same colours. Sun with Windows in dark mode turns dark; the other five stay as they are. Restart Cluvori: the theme is kept.
- [ ] #60 Settings > Appearance > Search bar: Lens. Tap Ctrl twice: the bar opens as a circle out of the owl; type a word from inside a document: the pane on the right shows the text with the word marked, the type, size, date and folder; arrows change it; Tab hides and shows it; Open, Show in folder and Copy path work. Back to Capsule: the owl pill again, no pane.
- [ ] #21 Settings > General: pick each preset and try it; Record… then Ctrl+Shift+F works; Alt+Tab is refused; Off: only the tray opens search. Start with Windows survives a restart. Folders: add D:\something, search finds its files within seconds; remove it, they go. Never look in: add a folder name, its files disappear after the rescan. Your data: Delete index (two clicks) then search still works after rebuilding.
- [ ] #22 Fresh Windows user (or delete %LocalAppData%\Cluvori): Welcome opens once; skip key and photos; tap Ctrl twice on the last step: the bar opens and the box says it works; Start searching closes the window; first name search within a minute of install. Welcome does not show on the next start.
- [ ] #23 Run Cluvori_0.1.0_x64-setup.exe (3.69 MB since 2026-12-11, was 5.96 MB; per user, no admin): finish page shows the Ctrl-twice line and the Teko line; app starts. Uninstall with "Delete the application data" ticked: %LocalAppData%\Cluvori is gone and Credential Manager has no Cluvori/GeminiKey. Install again, then install a newer build over it: settings and index kept. About > Check for updates says something sensible (the repo is private, so expect "could not check" until it is public).

## After launch
- [ ] #75 Dark wallpaper, Sun theme. Tap Ctrl twice, type "resume" one letter at a time: the card grows with the rows and the rows already there stay still while typing, no blank white card at any letter. Clear the box: the card folds back. Settings > Appearance > Motion: Off: the card changes size at once, nothing fades.
