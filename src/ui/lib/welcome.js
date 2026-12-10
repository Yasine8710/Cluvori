// First start (spec 4.1; issue #22): welcome, optional key, optional look mode, the shortcut.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const steps = [...document.querySelectorAll(".step")];
let at = 0;
let hasKey = false;

function go(i) {
  at = Math.max(0, Math.min(steps.length - 1, i));
  steps.forEach((s, j) => (s.hidden = j !== at));
  document.querySelectorAll(".dots i").forEach((d, j) => d.classList.toggle("on", j === at));
  $("w-back").hidden = at === 0;
  const last = at === steps.length - 1;
  $("w-next").textContent = last ? "Start searching" : at === 1 && !hasKey ? "Skip" : at === 2 ? (lookOn ? "Next" : "Skip") : "Next";
  if (at === 2) estimate();
}

$("w-back").addEventListener("click", () => go(at - 1));
$("w-next").addEventListener("click", async () => {
  if (at === steps.length - 1) {
    await invoke("onboarding_done", { startWithWindows: $("w-autostart").checked });
    return;
  }
  // No key: photo descriptions cannot work, so that step is skipped.
  go(at === 1 && !hasKey ? 3 : at + 1);
});

// ---------- step 0: reading ----------

function reading(p) {
  if (!p) return;
  $("w-reading").textContent = p.scanning
    ? `Reading your files… ${Number(p.files).toLocaleString()} so far.`
    : `${Number(p.files).toLocaleString()} files ready to search.`;
}
listen("names-progress", (e) => reading(e.payload));
invoke("names_status").then(reading);

// ---------- step 1: key ----------

$("w-get-key").addEventListener("click", () => invoke("open_link", { which: "key" }));
async function saveKey() {
  const key = $("w-key").value.trim();
  const msg = $("w-key-msg");
  if (!key) {
    msg.className = "msg bad";
    msg.textContent = "Paste your key first, or press Skip.";
    return;
  }
  $("w-key-save").disabled = true;
  msg.className = "msg";
  msg.textContent = "Checking with Gemini…";
  try {
    await invoke("key_save", { key });
    $("w-key").value = "";
    hasKey = true;
    msg.className = "msg good";
    msg.textContent = "Ready. You can describe files now.";
    go(at);
  } catch (e) {
    msg.className = "msg bad";
    msg.textContent = String(e);
  } finally {
    $("w-key-save").disabled = false;
  }
}
$("w-key-save").addEventListener("click", saveKey);
$("w-key").addEventListener("keydown", (e) => e.key === "Enter" && saveKey());
invoke("key_status").then((k) => {
  hasKey = !!(k && k.set);
  if (hasKey) {
    $("w-key-msg").className = "msg good";
    $("w-key-msg").textContent = "A key is already saved.";
  }
  go(at);
});

// ---------- step 2: photos ----------

let lookOn = false;
async function estimate() {
  const i = await invoke("looks_info");
  if (!i) return;
  const names = i.folders.map((f) => f.split(/[\\/]/).pop()).join(", ") || "none";
  const days = i.days <= 1 ? "about a day" : `about ${i.days} days`;
  $("w-look-estimate").textContent = `Folders: ${names}. ${i.pending.toLocaleString()} photos and videos, ${days} at the free limit.`;
}
$("w-look-on").addEventListener("click", async () => {
  await invoke("looks_enable", { on: true });
  lookOn = true;
  $("w-look-on").disabled = true;
  $("w-look-msg").className = "msg good";
  $("w-look-msg").textContent = "On. Photos are described in the background; you can turn this off in Settings.";
  go(at);
});

// ---------- step 3: try the shortcut ----------

listen("search-opened", () => {
  if (at !== 3) return;
  $("w-try").classList.add("done");
  $("w-try-text").textContent = "It works. Press Esc to close the bar.";
});
$("w-change").addEventListener("click", () => invoke("open_settings_at", { section: "general" }));

go(0);
