// The taskbar of the first screen: a drawn cursor tells how trayserve works, in a loop. It starts a
// second after the taskbar comes into view and stops while it is out of view.
// Every frame is computed from the time alone, so pausing, looping and the still version are exact.
(() => {
  const tr = (en, es) => globalThis.document?.documentElement.lang === "es" ? es : en;
  const { report, dot, tooltip } = trayStatus;
  const { json, PAGES, menuTexts, projectIcon } = trayDemo;

  const LENGTH = 16;
  const DELAY = 1000; // ms in view before it moves
  const FAILS = 1.6;
  const MENU = 5.35;
  const AGAIN = 6.8;
  const BACK = 9.2;
  const OPEN = 10.9;
  const CLOSE = 14.2;

  const SAY = [
    [0, tr("Four servers, all fine.", "Cuatro servidores. Todo en orden.")],
    [FAILS, tr("One stops answering.", "Uno deja de responder.")],
    [3.4, tr("Hover to see which.", "Pasá el mouse para ver cuál.")],
    [MENU - 0.1, tr("Right-click to start it again.", "Clic derecho para volver a iniciarlo.")],
    [AGAIN, tr("It’s starting…", "Está arrancando…")],
    [BACK, tr("And it’s back.", "Ya volvió.")],
    [OPEN - 0.1, tr("Click to open it.", "Hacé clic para abrirlo.")],
    [CLOSE, tr("Four servers, all fine.", "Cuatro servidores. Todo en orden.")],
  ];
  // [from, to, place]: the cursor rests between two moves. It ends where it began.
  const MOVES = [
    [2.4, 3.4, "icon"],
    [5.75, 6.35, "start"],
    [7.15, 7.75, "icon"],
    [11.5, 12.2, "page"],
    [13.1, 13.75, "close"],
    [14.45, 15.5, "rest"],
  ];
  const PRESSES = [MENU - 0.12, AGAIN - 0.12, OPEN - 0.12, CLOSE - 0.12];
  const TIPS = [[3.65, MENU - 0.1], [7.95, OPEN - 0.1]];
  const RINGS = [FAILS, AGAIN, BACK];
  const STILLS = [[4.6, tr("One stopped answering.", "Uno dejó de responder.")], [6.6], [8.6], [12.8]];

  const PROJECTS = [
    ["notes", "notes", { status: "ok", text: tr("Synced 2 min ago", "Sincronizado hace 2 min") }],
    ["shop", "shop", { status: "ok", text: tr("3 orders today", "3 pedidos hoy") }],
    ["docs", "neutral", { status: "ok", text: tr("Up to date", "Al día") }],
    ["photos", "photos", { status: "ok", text: tr("Up to date", "Al día") }],
  ].map(([name, shape, body]) => ({ name, shape, up: { is: "up", report: report(json(body)) } }));
  const STAR = 1;

  const phase = (t) => {
    if (t < FAILS || t >= BACK) return PROJECTS[STAR].up;
    return t < AGAIN ? { is: "down", red: true } : { is: "starting" };
  };
  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
  /** 0 to 1 and back to 0: in from `a`, out until `b`. */
  const shown = (t, a, b, time = 0.16) => clamp((t - a) / time) * clamp((b - t) / time);
  /** A hand: quick to leave, slow to arrive (minimum jerk, peak a little before the middle). */
  const hand = (p) => {
    const q = p ** 0.82;
    return q * q * q * (q * (q * 6 - 15) + 10);
  };

  const make = (html) => {
    const n = document.createElement("template");
    n.innerHTML = html;
    return n.content;
  };
  const SCENE = `
    <svg class="chev" viewBox="0 0 12 12"><path d="M2 8l4-4 4 4"/></svg>
    <div class="s-tray">${PROJECTS.map(() => "<span></span>").join("")}<i class="s-ring"></i></div>
    <time class="clock"></time>
    <div class="s-window"><div class="window-head"><span>localhost:5173</span><b><svg><use href="#close-icon"/></svg></b></div><div class="window-page">${PAGES[PROJECTS[STAR].name]}</div></div>
    <div class="s-tip"></div>
    <div class="s-menu"></div>
    <svg class="s-cursor" viewBox="0 0 20 28"><path d="M2 2v20l4.8-4.4 3.2 7.6 3.8-1.6-3.2-7.4H17z"/></svg>`;

  /** Builds the scene inside `bar`; `say` shows the sentence, always `text` if given. Returns what moves it. */
  function scene(bar, say, text) {
    const desk = bar.closest(".frame, #hero");
    bar.append(make(SCENE));
    const $ = (q) => bar.querySelector(q);
    const [tray, ring, win, tip, menu, cursor] = [".s-tray", ".s-ring", ".s-window", ".s-tip", ".s-menu", ".s-cursor"].map($);
    const icons = [...tray.querySelectorAll("span")];
    PROJECTS.forEach((p, i) => {
      icons[i].append(projectIcon(p.shape));
      icons[i].dataset.dot = dot(p.up);
    });
    $(".clock").textContent = document.getElementById("clock").textContent;
    for (const line of menuTexts(PROJECTS[STAR].name, "bun run dev")) {
      const row = document.createElement(line ? "p" : "hr");
      if (line) row.textContent = line;
      // It stopped on its own, so as in the real menu only Start can be used.
      if (line?.startsWith(tr("Runs:", "Ejecuta:")) || line === tr("Restart", "Reiniciar") || line === tr("Stop", "Detener")) row.className = "off";
      menu.append(row);
    }
    const rows = [...menu.querySelectorAll("p")];
    const startRow = rows.find((r) => r.textContent === tr("Start", "Iniciar"));
    const wall = trayWallpaper(desk.querySelector(".wall"), () => {
      const [b, d, i] = [bar.parentElement, desk, tray].map((n) => n.getBoundingClientRect());
      return {
        width: d.width,
        height: b.top - d.top,
        cell: innerWidth > 720 ? 4 : 3,
        center: [i.left + i.width / 2 - d.left, i.top + i.height / 2 - d.top],
        quiet: desk.querySelectorAll(".top :is(.brand, a), .pitch :is(h1, p), .install-row > *"),
        big: desk.querySelectorAll(".say"),
      };
    });
    let walled = "";
    let star = [0, 0];
    let at = {};
    let middle = 0;
    let hits = [];

    const box = (n) => {
      const b = bar.getBoundingClientRect();
      const r = n.getBoundingClientRect();
      return { x: r.left - b.left, y: r.top - b.top, w: r.width, h: r.height };
    };
    const inside = (n, fx, fy) => {
      const r = box(n);
      return [r.x + r.w * fx, r.y + r.h * fy];
    };
    const over = (n, x) => {
      n.style.left = `${clamp(x - n.offsetWidth / 2, 0, bar.clientWidth - n.offsetWidth)}px`;
    };

    function layout() {
      for (const n of [win, menu, tip]) n.style.transform = "none";
      wall.layout();
      walled = "";
      const [d, s] = [desk, icons[STAR]].map((n) => n.getBoundingClientRect());
      star = [s.left + s.width / 2 - d.left, s.top + s.height / 2 - d.top];
      // The arrow points at the left of the icon: the dot, at the right, has to stay in sight.
      const icon = inside(icons[STAR], 0.07, 0.28);
      middle = inside(icons[STAR], 0.5, 0.5)[0];
      over(menu, middle);
      at = {
        icon,
        rest: [Math.max(icon[0] - 250, bar.clientWidth * 0.12), -120],
        start: inside(startRow, 0.3, 0.55),
        page: inside(win, 0.42, 0.66),
        close: inside(win.querySelector("b"), 0.5, 0.5),
      };
      hits = rows.filter((r) => !r.className).map((r) => [r, box(r)]);
    }

    function cursorAt(t) {
      let from = at.rest;
      for (const [a, b, place] of MOVES) {
        const to = at[place];
        if (t < a) break;
        if (t < b) {
          const p = hand((t - a) / (b - a));
          const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
          const arc = Math.sin(Math.PI * p) * 0.09;
          return [from[0] + dx * p + dy * arc, from[1] + dy * p - dx * arc];
        }
        from = to;
      }
      return from;
    }

    const pop = (n, v, y, scale) => {
      n.style.opacity = v;
      n.style.transform = `translateY(${(1 - v) * y}px) scale(${1 - (1 - v) * scale})`;
    };

    function seek(t) {
      const now = phase(t);
      const color = dot(now);
      if (icons[STAR].dataset.dot !== color) icons[STAR].dataset.dot = color;

      const status = tooltip(PROJECTS[STAR].name, now).text;
      if (tip.textContent !== status) {
        tip.textContent = status;
        over(tip, middle);
      }
      pop(tip, Math.max(...TIPS.map(([a, b]) => shown(t, a, b, 0.14))), 4, 0);
      pop(menu, shown(t, MENU, AGAIN + 0.12, 0.12), 6, 0);
      pop(win, shown(t, OPEN, CLOSE + 0.2, 0.2), 24, 0.14);

      const [x, y] = cursorAt(t);
      const press = Math.max(...PRESSES.map((p) => shown(t, p - 0.08, p + 0.14, 0.1)));
      cursor.style.transform = `translate(${x - 2}px, ${y - 2}px) scale(${1 - press * 0.18})`;
      const menuOpen = t > MENU && t < AGAIN;
      for (const [r, b] of hits) r.classList.toggle("hot", menuOpen && x >= b.x && x <= b.x + b.w && y >= b.y && y < b.y + b.h);
      icons[STAR].classList.toggle("hot", menuOpen || Math.hypot(x - at.icon[0], y - at.icon[1]) < 18);

      const change = RINGS.findLast((r) => r <= t) ?? -9;
      const since = t - change;
      const age = since < trayWallpaper.WAVE ? since : undefined;
      // At rest the wallpaper is already there.
      const picture = age ?? color;
      if (walled !== picture) {
        walled = picture;
        wall.draw(
          PROJECTS.map((p, i) =>
            i === STAR
              ? { before: trayWallpaper.strength(phase(change - 0.01)), after: trayWallpaper.strength(now), tint: color, age, at: star }
              : { before: 1, after: 1, tint: "ok" },
          ),
        );
      }

      const p = clamp(since / 0.7);
      ring.style.setProperty("--c", `var(--${color})`);
      ring.style.opacity = p < 1 ? (1 - p) ** 1.5 : 0;
      ring.style.transform = `scale(${1 + 2.6 * (1 - (1 - p) ** 3)})`;

      const i = SAY.findLastIndex(([a]) => a <= t);
      if (say.textContent !== (text ?? SAY[i][1])) say.textContent = text ?? SAY[i][1];
      // The first sentence is already there when the loop begins again.
      const inn = i ? clamp((t - SAY[i][0]) / 0.2) : 1;
      const out = SAY[i + 1] ? clamp((SAY[i + 1][0] - t) / 0.12) : 1;
      say.style.opacity = Math.min(inn, out);
    }
    return { layout, seek };
  }

  // --- On the page ----------------------------------------------------------------------------
  const hero = document.getElementById("hero");
  const live = hero.querySelector(".s-bar .wrap");
  const button = document.getElementById("pause");
  const stills = document.getElementById("stills");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let moving;
  let frames = [];
  let t = 0;
  let paused = false;
  let visible = false;
  let last = 0;
  let frame = 0;
  let waiting = 0;

  function step(now) {
    // The first frame can carry a time from just before `last`.
    t = (t + clamp((now - last) / 1000, 0, 0.1)) % LENGTH;
    last = now;
    moving.seek(t);
    frame = requestAnimationFrame(step);
  }

  /** `now`: Play was pressed, so it moves without the delay. */
  function update(now = false) {
    const run = visible && !paused && !still.matches && !document.hidden;
    if (run === Boolean(frame || waiting)) return;
    if (run) {
      const go = () => {
        waiting = 0;
        last = performance.now();
        frame = requestAnimationFrame(step);
      };
      if (now) go();
      else waiting = setTimeout(go, DELAY);
    } else {
      clearTimeout(waiting);
      cancelAnimationFrame(frame);
      waiting = frame = 0;
    }
  }

  function arrange() {
    hero.classList.toggle("still", still.matches);
    stills.hidden = !still.matches;
    if (still.matches && !frames.length)
      frames = STILLS.map(([time, text]) => {
        const n = make('<div class="frame"><canvas class="wall"></canvas><p class="say"></p><div class="s-bar"><div class="in"></div></div></div>').firstChild;
        stills.append(n);
        return [scene(n.querySelector(".in"), n.querySelector(".say"), text), time];
      });
    if (!still.matches) moving ??= scene(live, hero.querySelector(".say"));
    for (const [s, time] of still.matches ? frames : [[moving, t]]) {
      s.layout();
      s.seek(time);
    }
    update();
  }

  button.onclick = () => {
    paused = !paused;
    button.querySelector("span").textContent = paused ? tr("Play", "Reproducir") : tr("Pause", "Pausar");
    button.querySelector("use").setAttribute("href", paused ? "#play-icon" : "#pause-icon");
    update(true);
  };
  // In view: at least half of the taskbar, where everything happens, is on the screen.
  new IntersectionObserver(([e]) => {
    visible = e.intersectionRatio >= 0.5;
    update();
  }, { threshold: 0.5 }).observe(live);
  document.addEventListener("visibilitychange", () => update());
  still.addEventListener("change", arrange);
  addEventListener("resize", arrange);
  hero.querySelector(".pitch").addEventListener("animationend", arrange);
  document.fonts?.ready.then(arrange);
  hero.classList.add("ready");
  arrange();

  // For captures: shows one moment of the story.
  globalThis.trayStory = {
    LENGTH,
    seek(time) {
      t = time % LENGTH;
      moving?.seek(t);
    },
    get time() {
      return t;
    },
    get running() {
      return Boolean(frame);
    },
  };
})();
