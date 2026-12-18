// The visitor's system, guessed once and changed with the buttons in "Add it to a project".
// Loaded before the page is drawn, so that the texts of another system never flash.
(() => {
  const OSES = ["win", "mac", "linux"];
  const guess = () => {
    const p = `${navigator.userAgentData?.platform ?? ""} ${navigator.platform ?? ""} ${navigator.userAgent}`;
    if (/iPhone|iPad|Android/i.test(p)) return "win";
    if (/Mac/i.test(p)) return "mac";
    if (/Linux|X11|CrOS/i.test(p)) return "linux";
    return "win";
  };
  let saved = null;
  try {
    saved = localStorage.getItem("trayserve-os");
  } catch {}
  const root = document.documentElement;
  root.dataset.os = OSES.includes(saved) ? saved : guess();

  globalThis.trayOs = {
    get: () => root.dataset.os,
    set(os) {
      if (!OSES.includes(os)) return;
      try {
        localStorage.setItem("trayserve-os", os);
      } catch {}
      const show = () => {
        root.dataset.os = os;
        dispatchEvent(new Event("trayos"));
      };
      // One cross-fade for every text and drawing that changes with the system.
      if (document.startViewTransition && !matchMedia("(prefers-reduced-motion: reduce)").matches) document.startViewTransition(show);
      else show();
    },
  };
})();
