// The search bar (spec 4.2). Backend calls go through window.__TAURI__.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const q = document.getElementById("q");

function hide() {
  invoke("search_hide");
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    hide();
  }
});

listen("search-open", () => {
  q.focus();
  q.select();
});
q.focus();
