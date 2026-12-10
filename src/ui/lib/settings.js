// Settings window (spec 4.4, 6, 7; issues #13, #16, #21).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

// ---------- sections ----------

function show(section) {
  const known = [...document.querySelectorAll(".panel")].map((p) => p.id);
  if (!known.includes(section)) section = "general";
  document.querySelectorAll(".panel").forEach((p) => (p.hidden = p.id !== section));
  document.querySelectorAll(".nav a").forEach((a) => {
    if (a.dataset.section === section) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  });
}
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
