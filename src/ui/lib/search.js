// The search bar (spec 4.2, 4.3; issue #8). Backend calls go through window.__TAURI__.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const q = document.getElementById("q");
const list = document.getElementById("results");
const status = document.getElementById("status");
const chipsBox = document.getElementById("chips");
const bar = document.getElementById("bar");
const tabsBox = document.getElementById("tabs");
const pane = document.getElementById("pane");

/** Every row of the last result; `rows` is what the chosen tab shows. */
let allRows = [];
let rows = [];
let tab = "all";
const TABS = [["all", "All"], ["docs", "Documents"], ["visual", "Photos and videos"]];
/** closed → pop → open → fold → gone → closed (design C, the capsule). */
let phase = "closed";
let phaseTimers = [];
let sel = 0;
let seq = 0;
let found = null;
let describeTimer = 0;
let asking = false;
/** Wait after the last keystroke before asking the AI (spec 4.2 step 3). */
const IDLE_MS = 600;
/** Matches the card's height transition in search.css. */
const GROW_MS = 260;
let content = null;
const icons = {};
const thumbs = {};
/** Show a grid when at least this share of rows are pictures or videos. */
const GRID_SHARE = 0.6;
/** Lens style (issue #60): the preview pane, hidden with Tab. */
const lens = () => document.documentElement.dataset.bar === "lens";
let paneOff = false;

// ---------- text helpers ----------

/** Lower case, accents and marks removed, char by char, with a map back to the original index. */
function foldMap(s) {
  let out = "";
  const map = [];
  [...s].forEach((c, i) => {
    const f = c.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    for (const _ of f) map.push(i);
    out += f;
  });
  return { out, map, chars: [...s] };
}

function words(s) {
  return foldMap(s).out.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
}

/** The name with the typed words marked. Built with DOM nodes, never innerHTML. */
function marked(name, query) {
  const { out, map, chars } = foldMap(name);
  const on = new Array(chars.length).fill(false);
  for (const w of words(query)) {
    let at = out.indexOf(w);
    while (at !== -1) {
      for (let k = at; k < at + w.length; k++) on[map[k]] = true;
      at = out.indexOf(w, at + w.length);
    }
  }
  const frag = document.createDocumentFragment();
  let buf = "";
  let cur = false;
  const flush = () => {
    if (!buf) return;
    if (cur) {
      const m = document.createElement("mark");
      m.textContent = buf;
      frag.append(m);
    } else frag.append(buf);
    buf = "";
  };
  chars.forEach((c, i) => {
    if (on[i] !== cur) {
      flush();
      cur = on[i];
    }
    buf += c;
  });
  flush();
  return frag;
}

function size(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

function when(secs) {
  const d = new Date(secs * 1000);
  const now = new Date();
  const days = Math.floor((now - d) / 86400000);
  if (d.toDateString() === now.toDateString()) return "Today";
  if (days <= 1) return "Yesterday";
  if (days < 7) return `${days} days ago`;
  const opts = d.getFullYear() === now.getFullYear() ? { month: "short", day: "numeric" } : { month: "short", year: "numeric" };
  return d.toLocaleDateString(undefined, opts);
}

const WHY = {
  name: "Name matches",
  folder: "Found by its folder",
  typo: "Close to what you typed",
  recent: "Recent",
  content: "Text inside matches",
  filters: "Matches the filters",
  look: "The picture matches",
};

// ---------- rendering ----------

function gridMode() {
  return rows.length >= 3 && rows.filter((r) => r.visual).length / rows.length >= GRID_SHARE;
}

/** `enter` plays the rows' slide-in: only for new results, not for a moved selection. */
let shown = new Set();
function render(enter = false) {
  const from = enter ? bar.getBoundingClientRect().height : 0;
  // Only files not on screen yet slide in: replaying it on every row blanked the card at each
  // keystroke (#75).
  const before = shown;
  shown = new Set(rows.map((r) => r.path));
  list.replaceChildren();
  list.classList.toggle("grid", gridMode());
  list.classList.toggle("enter", enter);
  rows.forEach((r, i) => {
    const li = document.createElement("li");
    li.className = "row";
    li.id = `r${i}`;
    li.setAttribute("role", "option");
    li.setAttribute("aria-selected", String(i === sel));
    li.draggable = true;
    li.dataset.i = i;
    li.style.setProperty("--i", String(Math.min(i, 12)));
    if (enter && !before.has(r.path)) li.classList.add("new");

    const img = document.createElement("img");
    img.className = r.visual && thumbs[r.path] ? "icon thumb" : "icon";
    img.alt = "";
    const src = (r.visual && thumbs[r.path]) || icons[r.ext];
    if (src) img.src = src;

    const text = document.createElement("div");
    text.className = "text";
    const name = document.createElement("div");
    name.className = "name";
    name.append(marked(r.name, q.value));
    const meta = document.createElement("div");
    meta.className = "meta";
    meta.textContent = r.place;
    text.append(name, meta);
    if (r.caption) {
      const cap = document.createElement("div");
      cap.className = "snippet caption";
      cap.append("Shows: ", marked(r.caption, q.value));
      text.append(cap);
    }
    if (r.snippet) {
      const sn = document.createElement("div");
      sn.className = "snippet";
      sn.append(marked(r.snippet, q.value));
      text.append(sn);
    }

    const side = document.createElement("div");
    side.className = "side";
    side.textContent = `${when(r.mtime)} · ${size(r.size)}`;

    li.append(img, text, side);
    if (i === sel) {
      const why = document.createElement("div");
      why.className = "why";
      why.textContent = r.cloud ? `${WHY[r.why] || ""} · Online only` : WHY[r.why] || "";
      text.append(why);
    }
    list.append(li);
  });
  q.setAttribute("aria-activedescendant", rows.length ? `r${sel}` : "");
  document.getElementById(`r${sel}`)?.scrollIntoView({ block: "nearest" });
  renderPane();
  renderStatus();
  if (enter) grow(from);
  fit();
}

/** New rows: the card grows (or shrinks) from its old height instead of jumping to the new one
 * while the rows still fade in, which flashed an empty white card (#75). The window keeps the
 * larger of the two heights until the card is done, so nothing is cut. */
let growing = 0;
let growTimer = 0;
const still = matchMedia("(prefers-reduced-motion: reduce)");
function grow(from) {
  bar.style.height = "";
  const to = bar.getBoundingClientRect().height;
  if (still.matches || Math.abs(to - from) < 2) return;
  growing = Math.max(from, to);
  bar.style.height = `${from}px`;
  bar.getBoundingClientRect(); // lay out the old height so the transition starts from it
  bar.style.height = `${to}px`;
  clearTimeout(growTimer);
  growTimer = setTimeout(() => {
    bar.style.height = "";
    growing = 0;
    fit();
  }, GROW_MS);
}

/** Lens only: the selected file larger, what is inside it, where it is, and its actions. */
function renderPane() {
  const r = rows[sel];
  pane.hidden = !lens() || paneOff || !r;
  if (pane.hidden) return;
  const el = (tag, cls, text) => Object.assign(document.createElement(tag), { className: cls, textContent: text ?? "" });
  const head = el("div", "pv-head");
  const img = el("img", r.visual && thumbs[r.path] ? "pv-icon thumb" : "pv-icon");
  img.alt = "";
  const src = (r.visual && thumbs[r.path]) || icons[r.ext];
  if (src) img.src = src;
  const title = el("div", "pv-title");
  const name = el("div", "pv-name");
  name.append(marked(r.name, q.value));
  const kind = r.ext ? r.ext.toUpperCase() : "File";
  title.append(name, el("div", "pv-meta", `${kind} · ${size(r.size)} · changed ${when(r.mtime).toLowerCase()}`));
  head.append(img, title);
  const parts = [head];
  const said = r.snippet ? ["Inside", r.snippet] : r.caption ? ["Shows", r.caption] : null;
  if (said) {
    const box = el("div", "pv-inside");
    box.append(el("div", "pv-label", said[0]), marked(said[1], q.value));
    parts.push(box);
  }
  const cut = r.path.lastIndexOf("\\");
  parts.push(el("div", "pv-path", cut > 0 ? r.path.slice(0, cut) : r.place));
  if (r.cloud) parts.push(el("div", "pv-meta", "Online only: opening it downloads it."));
  const acts = el("div", "pv-acts");
  [["open", "Open", "Enter"], ["reveal", "Show in folder", ""], ["copy", "Copy path", ""]].forEach(([a, label, key]) => {
    const b = el("button", a === "open" ? "pv-btn primary" : "pv-btn", label);
    b.type = "button";
    if (key) b.append(el("span", "pv-key", key));
    b.addEventListener("click", () => {
      act(a);
      q.focus();
    });
    acts.append(b);
  });
  parts.push(acts);
  pane.replaceChildren(...parts);
  pane.classList.remove("swap");
  void pane.offsetWidth;
  pane.classList.add("swap");
}

function renderStatus() {
  status.replaceChildren();
  if (!found) return;
  const line = document.createElement("span");
  if (asking) {
    line.textContent = "Asking Gemini what you mean…";
    line.className = "thinking";
  } else if (found.note) {
    line.textContent = found.note;
    line.className = "note";
  } else if (found.scanning && found.files) {
    line.textContent = found.about
      ? `Reading files, ${found.files.toLocaleString()} of about ${found.about.toLocaleString()}`
      : `Reading files, ${found.files.toLocaleString()} so far`;
  } else if (found.scanning) {
    line.textContent = "Reading your files…";
  } else if (!rows.length && q.value.trim()) {
    line.textContent = "Nothing found. Check the spelling, or describe the file in a few words.";
  } else if (found.recent && rows.length) {
    line.textContent = "Recent files";
  } else if (content && content.running && !rows.length) {
    line.textContent = `Reading the text inside documents, ${content.done.toLocaleString()} of ${content.total.toLocaleString()}`;
  } else if (rows.length) {
    line.textContent = "Enter open · Ctrl+Enter show in folder · Ctrl+C copy path";
    if (lens()) line.textContent += paneOff ? " · Tab shows the preview" : " · Tab hides the preview";
  }
  status.append(line);
}

async function loadThumbs() {
  const want = rows.filter((r) => r.visual && !(r.path in thumbs)).slice(0, 40).map((r) => r.path);
  if (!want.length) return;
  for (const p of want) thumbs[p] = ""; // asked once
  Object.assign(thumbs, await invoke("thumbs", { paths: want }));
  render();
}

async function loadIcons() {
  const missing = [...new Set(rows.map((r) => r.ext))].filter((e) => !(e in icons));
  if (!missing.length) return;
  Object.assign(icons, await invoke("icons", { exts: missing }));
  list.querySelectorAll(".row").forEach((li) => {
    const r = rows[li.dataset.i];
    const img = li.querySelector("img");
    if (r && icons[r.ext] && !img.src) img.src = icons[r.ext];
  });
}

let lastH = 0;
function fit() {
  const h = Math.ceil(growing || bar.getBoundingClientRect().height) + 20;
  if (h !== lastH) {
    lastH = h;
    invoke("search_resize", { height: h });
  }
}

function applyTab() {
  rows = tab === "all" ? allRows : allRows.filter((r) => (tab === "visual") === Boolean(r.visual));
}

/** Tabs only when the result mixes documents with pictures or videos. */
function renderTabs() {
  const visual = allRows.filter((r) => r.visual).length;
  const docs = allRows.length - visual;
  tabsBox.replaceChildren();
  tabsBox.hidden = !(visual && docs);
  if (tabsBox.hidden) {
    tab = "all";
    return;
  }
  const count = { all: allRows.length, docs, visual };
  for (const [id, label] of TABS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "tab";
    b.setAttribute("role", "tab");
    b.setAttribute("aria-selected", String(id === tab));
    b.textContent = `${label} ${count[id]}`;
    b.addEventListener("click", () => {
      tab = id;
      sel = 0;
      applyTab();
      renderTabs();
      render(true);
      q.focus();
    });
    tabsBox.append(b);
  }
}

function renderChips() {
  chipsBox.replaceChildren();
  for (const c of (found && found.chips) || []) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "chip";
    b.title = "Remove this filter";
    b.setAttribute("aria-label", `Remove filter ${c.label}`);
    b.append(c.label);
    const x = document.createElement("span");
    x.className = "x";
    x.setAttribute("aria-hidden", "true");
    x.textContent = "×";
    b.append(x);
    b.addEventListener("click", () => dropChip(c));
    chipsBox.append(b);
  }
}

// ---------- actions ----------

function show(res) {
  found = res;
  allRows = res.rows || [];
  sel = 0;
  renderTabs();
  applyTab();
  renderChips();
  render(true);
  loadIcons();
  loadThumbs();
}

async function run() {
  const mine = ++seq;
  const text = q.value;
  clearTimeout(describeTimer);
  describeTimer = 0;
  setAsking(false);
  const res = await invoke("search", { text });
  if (mine !== seq || !res) return; // a newer keystroke won
  show(res);
  if (text.trim()) {
    describeTimer = setTimeout(async () => {
      describeTimer = 0;
      if (mine === seq && (await invoke("wants_describe", { text }))) runDescribe(mine);
    }, IDLE_MS);
  }
}

async function runDescribe(mine = seq) {
  clearTimeout(describeTimer);
  describeTimer = 0;
  setAsking(true);
  renderStatus();
  const res = await invoke("describe", { text: q.value, locale: navigator.language || "en" });
  if (mine !== seq || !res) return;
  setAsking(false);
  show(res);
  // The owl hops when the AI's answer lands; restarting the class restarts the hop.
  bar.classList.remove("found");
  void bar.offsetWidth;
  bar.classList.add("found");
}

/** The owl looks around while Gemini works. */
function setAsking(on) {
  asking = on;
  bar.classList.toggle("asking", on);
}

async function dropChip(c) {
  if (!found || !found.query) return;
  const mine = ++seq;
  const res = await invoke("search_without", { query: found.query, field: c.field, value: c.value });
  if (mine !== seq || !res) return;
  show(res);
  q.focus();
}

async function act(action, i = sel) {
  const r = rows[i];
  if (!r) return;
  try {
    await invoke("result_act", { path: r.path, action });
    if (action !== "copy") closeBar();
    else flash("Path copied");
  } catch (e) {
    if (e === "gone") {
      allRows = allRows.filter((x) => x !== r);
      renderTabs();
      applyTab();
      sel = Math.min(sel, Math.max(0, rows.length - 1));
      render();
      flash("That file was moved or deleted.");
    }
  }
}

// ---------- open and close ----------

function setPhase(p) {
  bar.classList.remove("closed", "pop", "open", "fold", "gone");
  bar.classList.add(p);
  phase = p;
}

function later(ms, f) {
  phaseTimers.push(setTimeout(f, ms));
}

function openBar() {
  phaseTimers.forEach(clearTimeout);
  phaseTimers = [];
  bar.classList.remove("ready");
  setPhase("pop");
  later(130, () => setPhase("open"));
  later(420, () => bar.classList.add("ready"));
}

/** Plays the close (body folds, bar shrinks to the owl, the owl pops out), then hides the window. */
function closeBar() {
  if (phase === "closed") {
    invoke("search_hide");
    return;
  }
  if (phase === "fold" || phase === "gone") return;
  phaseTimers.forEach(clearTimeout);
  phaseTimers = [];
  setPhase("fold");
  later(380, () => setPhase("gone"));
  later(540, () => {
    bar.classList.remove("ready");
    setPhase("closed");
    invoke("search_hide");
  });
}

function flash(text) {
  status.replaceChildren(Object.assign(document.createElement("span"), { textContent: text, className: "flash" }));
}

/** Tiles per row in the grid. */
function columns() {
  const first = list.querySelector(".row");
  if (!first || !list.classList.contains("grid")) return 1;
  return Math.max(1, Math.round(list.clientWidth / first.getBoundingClientRect().width));
}

function move(by) {
  if (!rows.length) return;
  sel = (sel + by + rows.length) % rows.length;
  render();
}

q.addEventListener("input", run);

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    closeBar();
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    move(columns());
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    move(-columns());
  } else if ((e.key === "ArrowRight" || e.key === "ArrowLeft") && list.classList.contains("grid") && q.selectionStart === q.value.length) {
    e.preventDefault();
    move(e.key === "ArrowRight" ? 1 : -1);
  } else if (e.key === "Tab" && lens() && rows.length) {
    e.preventDefault();
    paneOff = !paneOff;
    renderPane();
    renderStatus();
    fit();
  } else if (e.key === "Enter") {
    e.preventDefault();
    // A description still waiting for its idle time: Enter asks now instead of opening.
    if (describeTimer && !e.ctrlKey) {
      clearTimeout(describeTimer);
      describeTimer = 0;
      invoke("wants_describe", { text: q.value }).then((yes) => (yes ? runDescribe() : act("open")));
    } else act(e.ctrlKey ? "reveal" : "open");
  } else if (e.key.toLowerCase() === "c" && e.ctrlKey && q.selectionStart === q.selectionEnd) {
    // With text selected in the box, Ctrl+C copies that text as usual.
    e.preventDefault();
    act("copy");
  }
});

list.addEventListener("click", (e) => {
  const li = e.target.closest(".row");
  if (!li) return;
  sel = Number(li.dataset.i);
  render();
  q.focus();
});
list.addEventListener("dblclick", (e) => {
  const li = e.target.closest(".row");
  if (li) act("open", Number(li.dataset.i));
});
list.addEventListener("dragstart", (e) => {
  const li = e.target.closest(".row");
  if (!li) return;
  e.preventDefault();
  invoke("drag_out", { path: rows[li.dataset.i].path });
});

const opened = listen("search-open", () => {
  openBar();
  q.focus();
  q.select();
  run();
});
// Focus moved away (spec 4.2): the backend asks for the close instead of hiding at once.
const closing = listen("search-close", closeBar);
listen("names-progress", (ev) => {
  if (!found) return;
  Object.assign(found, ev.payload);
  if (!ev.payload.scanning) run();
  else renderStatus();
});

listen("content-progress", (ev) => {
  content = ev.payload;
  renderStatus();
});

new ResizeObserver(fit).observe(bar);
// The bar style can arrive after the first results: draw them again for the new style.
new MutationObserver(() => rows.length && render()).observe(document.documentElement, { attributes: true, attributeFilter: ["data-bar"] });
q.focus();
run();
// The bar is made for each open (low idle RAM): ask to be shown once the open can be heard.
Promise.all([opened, closing]).then(() => invoke("search_ready"));
