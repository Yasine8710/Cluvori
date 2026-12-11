// Motion (and later the theme) for every window (issue #58): set on <html>, CSS follows.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const apply = (a) => {
    if (a && a.motion) document.documentElement.dataset.motion = a.motion;
  };
  invoke("appearance_get").then(apply);
  listen("appearance", (e) => apply(e.payload));
})();
