// Show one pass through the projects. Once someone takes over, only Play starts another pass.
(() => {
  const tr = (en, es) => globalThis.document?.documentElement.lang === "es" ? es : en;
  const demo = globalThis.trayDemo;
  const screen = document.querySelector(".screen");
  if (!demo?.servers || !screen) return;

  const cursor = screen.querySelector(".cursor");
  const mark = screen.querySelector(".click-mark");
  const toggle = document.querySelector("#tour");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let visible = false;
  let enabled = !still.matches;
  let run;
  let next = 0;
  const order = ["notes", "docs", "photos", "shop"];

  function update() {
    toggle.hidden = still.matches;
    toggle.querySelector("span").textContent = enabled ? tr("Pause demo", "Pausar demo") : tr("Play demo", "Reproducir demo");
    toggle.querySelector("use").setAttribute("href", enabled ? "#pause-icon" : "#play-icon");
  }

  function cancel(keepMenu = false) {
    if (!run) return;
    run.abort();
    run = null;
    cursor.classList.remove("on");
    mark.getAnimations().forEach((a) => a.cancel());
    demo.menu.querySelector(".aim")?.classList.remove("aim");
    if (!keepMenu) demo.closeMenu();
    demo.hover(null);
  }

  function pause(keepMenu = false) {
    enabled = false;
    cancel(keepMenu);
    update();
  }

  async function play(signal) {
    // Await the actual pointer movement. Cancelling also cancels the pending press or dwell.
    async function animate(frames, duration) {
      const motion = cursor.animate(frames, { duration, easing: "cubic-bezier(.35,.06,.2,1)" });
      const stop = () => motion.cancel();
      signal.addEventListener("abort", stop, { once: true });
      try {
        await motion.finished;
        signal.throwIfAborted();
      } finally {
        signal.removeEventListener("abort", stop);
      }
    }
    const wait = (ms) => animate([], ms);
    const press = () => {
      mark.style.translate = cursor.style.translate;
      mark.animate([{ scale: .5, opacity: .9 }, { scale: 1.65, opacity: 0 }], { duration: 430, easing: "ease-out" });
      return animate([{ scale: 1 }, { scale: .72 }, { scale: 1 }], 200);
    };
    const move = async (node, duration) => {
      const a = node.getBoundingClientRect();
      const b = screen.getBoundingClientRect();
      const translate = `${a.left - b.left + a.width * .3}px ${a.top - b.top + a.height * .43}px`;
      await animate([{ translate: getComputedStyle(cursor).translate }, { translate }], duration);
      cursor.style.translate = translate;
    };

    await wait(1100);
    cursor.classList.add("on");
    for (; next < order.length; next++) {
      const app = demo.servers.find((s) => s.name === order[next]);
      if (app.hidden || (app === demo.current() && app.code === 200)) continue;
      await move(app.button, 650);
      demo.hover(app);
      await wait(850);
      // Show how to launch the stopped gallery before opening its page.
      if (app.stopped) {
        await press();
        demo.showMenu(app, true);
        const start = [...demo.menu.querySelectorAll("button")].find((b) => b.textContent === tr("Start", "Iniciar"));
        await move(start, 540);
        start.classList.add("aim");
        await wait(380);
        await press();
        start.click();
        await move(app.button, 480);
        demo.hover(app);
        await wait(1750);
      }
      await press();
      demo.open(app, true);
      await wait(2400);
    }
    next = 0;
    pause();
  }

  function sync() {
    cancel();
    if (!visible || document.hidden || !enabled || still.matches) return;
    run = new AbortController();
    play(run.signal).catch((error) => {
      if (error.name !== "AbortError") {
        pause();
        throw error;
      }
    });
  }

  toggle.onclick = () => {
    enabled = !enabled;
    update();
    sync();
  };
  for (const area of [screen, document.querySelector(".side")]) {
    for (const type of ["pointerdown", "keydown", "focusin", "pointerover"]) {
      area.addEventListener(type, (event) => {
        if (!enabled || !event.isTrusted) return;
        if (type === "pointerover" && !event.target.closest("button, .tray, .answer, .menu")) return;
        pause(demo.menu.contains(event.target));
      }, { capture: true, passive: true });
    }
  }
  still.addEventListener("change", () => pause());
  document.addEventListener("visibilitychange", sync);
  addEventListener("trayos", sync);
  addEventListener("resize", sync);
  new IntersectionObserver(([entry]) => {
    visible = entry.intersectionRatio >= .55;
    sync();
  }, { threshold: .55 }).observe(screen);
  update();
})();
