// Theme (issue #59) and motion (issue #58) for every window: set on <html>, CSS follows.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const root = document.documentElement;
  const set = (a) => {
    if (a.motion) root.dataset.motion = a.motion;
    if (a.theme) root.dataset.theme = a.theme;
  };
  /** A theme change cross-fades the whole window, unless motion is off or it is the first paint. */
  window.applyAppearance = (a, fade = true) => {
    if (!a) return;
    const changes = a.theme && a.theme !== root.dataset.theme;
    const still = (a.motion || root.dataset.motion) === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (fade && changes && !still && document.startViewTransition) document.startViewTransition(() => set(a));
    else set(a);
  };
  invoke("appearance_get").then((a) => window.applyAppearance(a, false));
  listen("appearance", (e) => window.applyAppearance(e.payload));
})();
