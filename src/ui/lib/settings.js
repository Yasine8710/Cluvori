// Settings window (spec 4.4, 6, 7; issues #13, #16, #21).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

// ---------- sections ----------

function show(section) {
  const known = [...document.querySelectorAll(".panel")].map((p) => p.id);
  if (!known.includes(section)) section = "general";
  const panel = $(section);
  const was = !panel.hidden;
  document.querySelectorAll(".panel").forEach((p) => (p.hidden = p.id !== section));
  document.querySelectorAll(".nav a").forEach((a) => {
    if (a.dataset.section === section) {
      a.setAttribute("aria-current", "page");
      document.querySelector(".nav-ind").style.setProperty("--y", `${a.offsetTop}px`);
    } else a.removeAttribute("aria-current");
  });
  if (!was) {
    // Replay the slide-in for a newly shown section only.
    panel.classList.remove("enter");
    void panel.offsetWidth;
    panel.classList.add("enter");
  }
}

// ---------- the Saved pill and Find a setting ----------

let savedTimer = 0;
function saved() {
  const s = $("saved");
  s.textContent = "Saved";
  s.classList.add("show");
  clearTimeout(savedTimer);
  savedTimer = setTimeout(() => s.classList.remove("show"), 1600);
}

/** Jumps to the first section whose card or heading holds the typed words, and marks the card. */
function find() {
  const q = $("find").value.trim().toLowerCase();
  if (q.length < 2) return;
  for (const p of document.querySelectorAll(".panel")) {
    const hit = [...p.querySelectorAll(".head, .card")].find((c) => !c.hidden && c.textContent.toLowerCase().includes(q));
    if (!hit) continue;
    if (location.hash.slice(1) !== p.id) history.replaceState(null, "", `#${p.id}`);
    show(p.id);
    hit.classList.add("hit");
    setTimeout(() => hit.classList.remove("hit"), 1200);
    return;
  }
}
$("find").addEventListener("input", find);
window.addEventListener("hashchange", () => show(location.hash.slice(1)));
listen("settings-section", (e) => {
  location.hash = e.payload;
  show(e.payload);
});
show(location.hash.slice(1));

// ---------- describing: the Gemini key ----------

function renderKey(k) {
  $("key-none").hidden = k.set;
  $("key-set").hidden = !k.set;
  $("key-tail").textContent = k.tail;
  $("key-model").textContent = k.model;
}

$("get-key").addEventListener("click", () => invoke("open_link", { which: "key" }));

async function saveKey() {
  const btn = $("key-save");
  const msg = $("key-msg");
  const key = $("key").value.trim();
  if (!key) {
    msg.className = "msg bad";
    msg.textContent = "Paste your key first.";
    $("key").focus();
    return;
  }
  btn.disabled = true;
  msg.className = "msg";
  msg.textContent = "Checking with Gemini…";
  try {
    const k = await invoke("key_save", { key });
    $("key").value = "";
    msg.textContent = "";
    renderKey(k);
  } catch (e) {
    msg.className = "msg bad";
    msg.textContent = String(e);
  } finally {
    btn.disabled = false;
  }
}
$("key-save").addEventListener("click", saveKey);
$("key").addEventListener("keydown", (e) => {
  if (e.key === "Enter") saveKey();
});
$("key-remove").addEventListener("click", async () => renderKey(await invoke("key_remove")));

invoke("key_status").then((k) => k && renderKey(k));

// ---------- shared: folder lists ----------

function folderName(p) {
  return p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
}

/** Renders `folders` into `ul`, each with Remove; `onChange` gets the new list. */
function renderFolders(ul, folders, onChange) {
  ul.replaceChildren();
  folders.forEach((f, i) => {
    const li = document.createElement("li");
    const span = document.createElement("span");
    span.className = "path";
    span.title = f;
    span.textContent = f;
    const rm = document.createElement("button");
    rm.type = "button";
    rm.textContent = "Remove";
    rm.setAttribute("aria-label", `Remove ${folderName(f)}`);
    rm.addEventListener("click", async () => {
      await onChange(folders.filter((_, j) => j !== i));
      saved();
    });
    li.append(span, rm);
    ul.append(li);
  });
}

document.querySelectorAll("[data-go]").forEach((b) =>
  b.addEventListener("click", () => {
    location.hash = b.dataset.go;
  }),
);

// ---------- photos: look mode (spec 7.2) ----------

let look = null;
let consentOpen = false;
let clearArmed = false;

function lookState(i) {
  const n = (x) => Number(x || 0).toLocaleString();
  if (i.reason === "limit" && i.paused_until) {
    const when = new Date(i.paused_until * 1000).toLocaleString(undefined, { weekday: "long", hour: "numeric", minute: "2-digit" });
    return `Described ${n(i.described)}. Paused until ${when}: daily free limit.`;
  }
  if (i.reason === "key") return "Stopped: the Gemini key did not work. Check it in Describing.";
  if (i.reason === "offline") return `Described ${n(i.described)}. Gemini could not be reached; trying again soon.`;
  if (i.running) return `Describing photos, ${n(i.done)} of ${n(i.total)}. ${n(i.described)} described so far.`;
  if (i.pending) return `Described ${n(i.described)}. ${n(i.pending)} waiting.`;
  return `All ${n(i.described)} photos and videos are described.`;
}

function renderLook(i) {
  look = i;
  $("look-nokey").hidden = i.key;
  $("look-off").hidden = !i.key || i.enabled || consentOpen;
  $("look-consent").hidden = !i.key || i.enabled || !consentOpen;
  $("look-on").hidden = !i.enabled;
  $("look-state").textContent = lookState(i);
  $("look-folder-names").textContent = i.folders.length ? i.folders.map(folderName).join(", ") : "none yet: add one below";
  const days = i.days <= 1 ? "about a day" : `about ${i.days} days`;
  $("look-estimate").textContent = `That is ${i.pending.toLocaleString()} photos and videos, ${days} at the free limit.`;
  $("look-yes").disabled = !i.folders.length;
  renderFolders($("look-folders"), i.folders, async (f) => renderLook(await invoke("looks_folders_set", { folders: f })));
}

$("look-start").addEventListener("click", () => {
  consentOpen = true;
  renderLook(look);
  $("look-yes").focus();
});
$("look-no").addEventListener("click", () => {
  consentOpen = false;
  renderLook(look);
});
$("look-yes").addEventListener("click", async () => {
  consentOpen = false;
  renderLook(await invoke("looks_enable", { on: true }));
});
$("look-stop").addEventListener("click", async () => renderLook(await invoke("looks_enable", { on: false })));
$("look-terms").addEventListener("click", () => invoke("open_link", { which: "terms" }));
$("look-clear").addEventListener("click", async () => {
  // Two clicks, no pop-up dialog.
  if (!clearArmed) {
    clearArmed = true;
    $("look-clear").textContent = "Click again to delete";
    setTimeout(() => {
      clearArmed = false;
      $("look-clear").textContent = "Delete descriptions";
    }, 4000);
    return;
  }
  clearArmed = false;
  $("look-clear").textContent = "Delete descriptions";
  renderLook(await invoke("looks_clear"));
});
$("look-add").addEventListener("click", async () => {
  const f = await invoke("pick_folder");
  if (f && look && !look.folders.includes(f)) renderLook(await invoke("looks_folders_set", { folders: [...look.folders, f] }));
});
listen("looks-progress", async () => renderLook(await invoke("looks_info")));
invoke("looks_info").then((i) => i && renderLook(i));

// ---------- general: shortcut (spec 4.4) and switches ----------

let general = null;

function renderGeneral(g) {
  general = g;
  const presets = ["double-ctrl", "double-shift", "double-alt", "off"];
  const kind = presets.includes(g.shortcut) ? g.shortcut : "combo";
  document.querySelectorAll("input[name=sc]").forEach((r) => (r.checked = r.value === kind));
  if (kind === "combo") $("sc-combo").textContent = g.shortcut;
  $("opt-fullscreen").checked = g.ignore_fullscreen;
  $("opt-autostart").checked = g.start_with_windows;
  $("opt-content").checked = g.content_search;
  renderFolders($("folders-list"), g.folders, async (f) => renderGeneral(await invoke("folders_set", { folders: f })));
  if (document.activeElement !== $("exclusions")) $("exclusions").value = g.exclusions.join("\n");
  const n = (x) => Number(x || 0).toLocaleString();
  $("data-counts").textContent = `${n(g.files)} files found by name · ${n(g.documents)} documents read · ${n(g.described)} photos and videos described.`;
  $("about-version").textContent = g.version;
  renderMotion(g.motion || "full");
  renderBar(g.bar || "capsule");
  document.querySelectorAll("input[name=theme]").forEach((r) => (r.checked = r.value === (g.theme || "sun")));
}

// ---------- appearance: theme ----------

document.querySelectorAll("input[name=theme]").forEach((r) =>
  r.addEventListener("change", async () => {
    window.applyAppearance({ theme: r.value });
    try {
      renderGeneral(await invoke("settings_set", { set: { theme: r.value } }));
      saved();
    } catch (e) {
      $("motion-hint").textContent = String(e);
    }
  }),
);

// ---------- appearance: motion ----------

const MOTION_HINT = {
  full: "Bounces, slides and fades.",
  calm: "Fades and slides, no bounces.",
  off: "Nothing moves.",
};

/** Checks `value` in the segmented choice `name` and slides its highlight there. */
function renderSeg(name, value) {
  const radios = [...document.querySelectorAll(`input[name=${name}]`)];
  radios.forEach((r) => (r.checked = r.value === value));
  const at = Math.max(0, radios.findIndex((r) => r.checked));
  radios[0].closest(".seg").querySelector(".seg-ind").style.setProperty("--x", `${at * 66}px`);
}

function renderMotion(m) {
  renderSeg("motion", m);
  $("motion-hint").textContent = MOTION_HINT[m] || "";
}

// ---------- appearance: search bar style (issue #60) ----------

const BAR_HINT = {
  capsule: "The owl stretches into the bar.",
  lens: "Opens from the owl, with a preview of the file. Tab hides it.",
};

function renderBar(b) {
  renderSeg("bar", b);
  $("bar-hint").textContent = BAR_HINT[b] || "";
}

document.querySelectorAll("input[name=bar]").forEach((r) =>
  r.addEventListener("change", async () => {
    renderBar(r.value);
    try {
      renderGeneral(await invoke("settings_set", { set: { bar: r.value } }));
      saved();
    } catch (e) {
      $("bar-hint").textContent = String(e);
    }
  }),
);

document.querySelectorAll("input[name=motion]").forEach((r) =>
  r.addEventListener("change", async () => {
    document.documentElement.dataset.motion = r.value;
    renderMotion(r.value);
    try {
      renderGeneral(await invoke("settings_set", { set: { motion: r.value } }));
      saved();
    } catch (e) {
      $("motion-hint").textContent = String(e);
    }
  }),
);

async function setShortcut(value) {
  const msg = $("sc-msg");
  try {
    const v = await invoke("shortcut_set", { value });
    msg.className = "msg good";
    msg.textContent = v === "off" ? "Off. Use the tray icon to search." : "Saved.";
    general.shortcut = v;
    renderGeneral(general);
    saved();
  } catch (e) {
    msg.className = "msg bad";
    msg.textContent = String(e);
    renderGeneral(general);
  }
}

document.querySelectorAll("input[name=sc]").forEach((r) =>
  r.addEventListener("change", () => {
    if (r.value === "combo") {
      if (/\+/.test($("sc-combo").textContent)) setShortcut($("sc-combo").textContent);
      else startRecording();
    } else setShortcut(r.value);
  }),
);

/** Turns a keydown into "Ctrl+Shift+F"; null while only modifiers are held. */
function comboOf(e) {
  const mods = ["Control", "Shift", "Alt", "Meta", "AltGraph"];
  if (mods.includes(e.key)) return null;
  let key = e.key;
  if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
  else if (/^Digit[0-9]$/.test(e.code)) key = e.code.slice(5);
  else if (key === " ") key = "Space";
  else if (key.startsWith("Arrow")) key = key.slice(5);
  const parts = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Win");
  parts.push(key.length === 1 ? key.toUpperCase() : key);
  return parts.join("+");
}

let recording = false;
function startRecording() {
  recording = true;
  $("sc-record").textContent = "Press the keys…";
  $("sc-record").classList.add("recording");
  $("sc-msg").className = "msg";
  $("sc-msg").textContent = "Press the shortcut you want, or Esc to cancel.";
}
function stopRecording() {
  recording = false;
  $("sc-record").textContent = "Record…";
  $("sc-record").classList.remove("recording");
}
$("sc-record").addEventListener("click", (e) => {
  e.preventDefault();
  startRecording();
});
document.addEventListener("keydown", (e) => {
  if (!recording) return;
  e.preventDefault();
  if (e.key === "Escape") {
    stopRecording();
    $("sc-msg").textContent = "";
    renderGeneral(general);
    return;
  }
  const combo = comboOf(e);
  if (!combo) return;
  stopRecording();
  $("sc-combo").textContent = combo;
  setShortcut(combo);
});

async function setSwitch(name, value) {
  try {
    renderGeneral(await invoke("settings_set", { set: { [name]: value } }));
    saved();
  } catch (e) {
    $("sc-msg").className = "msg bad";
    $("sc-msg").textContent = String(e);
    renderGeneral(general);
  }
}
$("opt-fullscreen").addEventListener("change", (e) => setSwitch("ignore_fullscreen", e.target.checked));
$("opt-autostart").addEventListener("change", (e) => setSwitch("start_with_windows", e.target.checked));
$("opt-content").addEventListener("change", (e) => setSwitch("content_search", e.target.checked));

// ---------- folders ----------

$("folders-add").addEventListener("click", async () => {
  const f = await invoke("pick_folder");
  if (f && general && !general.folders.includes(f)) {
    renderGeneral(await invoke("folders_set", { folders: [...general.folders, f] }));
    saved();
  }
});
$("exclusions-save").addEventListener("click", async () => {
  const list = $("exclusions").value.split(/\r?\n/).map((x) => x.trim()).filter(Boolean);
  renderGeneral(await invoke("exclusions_set", { exclusions: list }));
  $("exclusions-msg").className = "msg good";
  $("exclusions-msg").textContent = "Saved. Cluvori is reading your folders again.";
  saved();
});

// ---------- your data ----------

let deleteArmed = false;
$("data-rescan").addEventListener("click", async () => {
  await invoke("rescan_now");
  $("data-msg").className = "msg good";
  $("data-msg").textContent = "Reading your folders again.";
});
$("data-folder").addEventListener("click", () => invoke("open_data_folder"));
$("data-delete").addEventListener("click", async () => {
  if (!deleteArmed) {
    deleteArmed = true;
    $("data-delete").textContent = "Click again to delete";
    setTimeout(() => {
      deleteArmed = false;
      $("data-delete").textContent = "Delete index";
    }, 4000);
    return;
  }
  deleteArmed = false;
  $("data-delete").textContent = "Delete index";
  renderGeneral(await invoke("index_delete"));
  $("data-msg").className = "msg good";
  $("data-msg").textContent = "Deleted. Cluvori is building it again from your files.";
});

// ---------- about ----------

$("about-repo").addEventListener("click", () => invoke("open_link", { which: "repo" }));
$("about-teko").addEventListener("click", () => invoke("open_link", { which: "teko" }));
$("about-update").addEventListener("click", async () => {
  const btn = $("about-update");
  btn.disabled = true;
  $("about-update-msg").className = "msg";
  $("about-update-msg").textContent = "Checking…";
  const u = await invoke("update_check");
  btn.disabled = false;
  $("about-update-msg").textContent = u ? u.message : "";
  if (u && u.newer) {
    const get = document.createElement("button");
    get.type = "button";
    get.className = "link";
    get.textContent = " Download";
    get.addEventListener("click", () => invoke("open_link", { which: "releases" }));
    $("about-update-msg").append(" ", get);
  }
});

async function loadGeneral() {
  const g = await invoke("settings_get");
  if (g) renderGeneral(g);
  const st = await invoke("shortcut_status");
  if (st && st.problem) $("sc-problem").textContent = st.problem;
}
loadGeneral();
