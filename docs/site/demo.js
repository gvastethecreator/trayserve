// The taskbar on the page. It follows the rules of src/main.rs: same phases, same menu, same texts.
(() => {
  const { paint } = trayIcon;
  const { report, dot, word, tooltip, TIP_MAX } = trayStatus;
  const $ = (q, el = document) => el.querySelector(q);
  const el = (tag, props, ...kids) => {
    const n = Object.assign(document.createElement(tag), props);
    n.append(...kids);
    return n;
  };
  const START_TIME = 1600;
  const DWELL = 350;
  const HOLD = 500;

  // Windows process ids are multiples of 4.
  const newPid = () => 4 * Math.floor(1000 + Math.random() * 5000);
  const server = (name, shape, port, start, body, more) => ({
    name, shape, port, start, body, code: 200, stopped: false, seenUp: false, starting: 0, pid: newPid(), hidden: false, ...more,
  });
  const json = (o) =>
    `{\n${Object.entries(o).map(([k, v]) => `  "${k}": ${JSON.stringify(v)}`).join(",\n")}\n}`;

  const servers = [
    server("notes", "notes", 3000, "node server.js", json({ status: "ok", text: "Synced 2 min ago" })),
    server("shop", "shop", 5173, "bun run dev", json({ status: "warn", text: "2 jobs waiting", lines: ["Last backup: yesterday"] })),
    server("docs", "neutral", 4321, "node docs.js", json({ status: "fail", text: "Search index is missing" })),
    server("photos", "photos", 8000, "python app.py", json({ status: "ok", text: "Up to date" }), { code: 0, stopped: true }),
  ];

  const PAGES = {
    notes: "<h3>Notes</h3><ul><li>Groceries<span>today</span></li><li>Ideas for the garden<span>yesterday</span></li><li>Books to return<span>Monday</span></li></ul>",
    shop: "<h3>Orders</h3><ul><li>Walnut desk lamp<span>packed</span></li><li>Linen notebook, 2<span>waiting</span></li><li>Ceramic mug<span>waiting</span></li></ul>",
    docs: "<h3>Getting started</h3><p>Install the tools, copy the example settings and run the first build.</p><p>The next page explains how to add your own templates.</p>",
    photos: `<h3>Photos</h3><div class="grid">${["5a,b8", "3d,cfcfcf", "777,d8d8d8", "444,a2a2a2", "8a8a8a,ddd", "2f2f2f,999", "666,c4c4c4", "505050,bdbdbd"]
      .map((p) => {
        const [a, b] = p.split(",").map((c) => (c.length === 2 ? c.repeat(3) : c));
        return `<i style="--a:#${a};--b:#${b}"></i>`;
      })
      .join("")}</div>`,
  };

  /** The program's menu, top to bottom. `null` is a line. */
  const menuTexts = (name, start, login) => [
    `Open ${name}`, null, "Start", "Restart", "Stop", `Runs: ${start}`, null,
    `${login ? "✓ " : ""}Show when Windows starts`, null, "Quit (the server keeps running)",
  ];
  globalThis.trayDemo = { json, PAGES, menuTexts };

  const [tray, tip, menu, balloon, win, form, body, note, gone, bar] = [
    "#tray", "#tip", "#menu", "#balloon", "#window", "#answer", "#body", "#note", "#gone", ".bar-in",
  ].map((q) => $(q));
  const small = matchMedia("(max-width: 720px)");
  let selected = servers[1];
  let hovered = null;
  let menuFor = null;
  let opened = null;

  // --- The wallpaper ---------------------------------------------------------------------------
  const desk = $(".desk");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const within = (n, box) => {
    const [a, b] = [n.getBoundingClientRect(), box.getBoundingClientRect()];
    return [a.left + a.width / 2 - b.left, a.top + a.height / 2 - b.top];
  };
  const wall = trayWallpaper($(".wall", desk), () => ({
    width: desk.clientWidth,
    height: $(".bar").offsetTop,
    cell: $("canvas", tray).offsetWidth / $("canvas", tray).width,
    center: within(tray, desk),
    quiet: desk.querySelectorAll(".brand, .top nav a, h1, .pitch p"),
  }));
  let deskVisible = true;
  let lastWave = -Infinity;
  let wallFrame = 0;

  /** Sends the wave of a server whose dot changed. */
  function wave(s, to, after) {
    const now = performance.now();
    s.rings = { before: s.rings.after, after, tint: to };
    // Never more than three a second, however fast someone clicks.
    if (deskVisible && !still.matches && !document.hidden && now - lastWave > 400) {
      lastWave = now;
      Object.assign(s.rings, { since: now, at: within(s.button, desk) });
    }
    wallFrame ||= requestAnimationFrame(drawWall);
  }

  function drawWall(now) {
    const skip = !deskVisible || still.matches || document.hidden;
    for (const { rings } of servers) {
      rings.age = rings.since ? Math.max(0, (now - rings.since) / 1000) : undefined;
      if (skip || rings.age >= trayWallpaper.WAVE) rings.since = rings.age = undefined;
    }
    wall.draw(servers.map((s) => s.rings));
    wallFrame = servers.some((s) => s.rings.since) ? requestAnimationFrame(drawWall) : 0;
  }

  function layoutWall() {
    wall.layout();
    wallFrame ||= requestAnimationFrame(drawWall);
  }

  new IntersectionObserver(([e]) => (deskVisible = e.isIntersecting)).observe(desk);

  // --- The program's worker -------------------------------------------------------------------
  function phase(s) {
    if (s.code === 200 && !s.starting) {
      s.stopped = false;
      s.seenUp = true;
      return { is: "up", report: report(s.body) };
    }
    if (s.starting) return { is: "starting" };
    return s.stopped ? { is: "stopped" } : { is: "down", red: s.seenUp };
  }

  function start(s) {
    if (s.code === 200 && !s.starting) return say(s, "It is already responding.");
    // Every server here was started by its icon, so one that fails is still remembered.
    if (s.code === 500 || s.starting) return say(s, `It was already started and still runs: process ${s.pid}. Use Restart or Stop.`);
    s.stopped = false;
    s.pid = newPid();
    s.starting = setTimeout(() => {
      s.starting = 0;
      s.code = 200;
      render();
    }, START_TIME);
    render();
  }

  function stop(s) {
    if (s.code === 0 && !s.starting) return say(s, `Nothing is listening on port ${s.port}.`);
    clearTimeout(s.starting);
    Object.assign(s, { starting: 0, code: 0, stopped: true });
    render();
  }

  function restart(s) {
    stop(s);
    start(s);
  }

  function login(s) {
    s.login = !s.login;
    say(s, s.login ? "It will show when Windows starts." : "It will not show when Windows starts.");
  }

  function quit(s) {
    s.hidden = true;
    if (hovered === s) hovered = null;
    if (selected === s) selected = servers.find((x) => !x.hidden) ?? s;
    gone.hidden = false;
    $("span", gone).textContent = `The icon of ${s.name} is closed. ${s.code ? "Its server keeps running." : "Its server was not running."}`;
    render();
    $("button", gone).focus();
  }

  $("button", gone).onclick = () => {
    for (const s of servers) s.hidden = false;
    gone.hidden = true;
    render();
    selected.button.focus();
  };

  let balloonTimer;
  function say(s, text) {
    balloon.replaceChildren(el("b", { textContent: s.name }), text);
    balloon.hidden = false;
    clearTimeout(balloonTimer);
    balloonTimer = setTimeout(() => {
      balloon.hidden = true;
      render();
    }, 5000);
    render();
  }

  // --- Drawing --------------------------------------------------------------------------------
  function explain(s, p, t) {
    if (p.is === "starting") return "It stays gray until the first 2xx, for up to 60 seconds.";
    if (p.is === "stopped") return "You stopped it, so it is gray and not red.";
    if (s.code === 0) return "It was answering and stopped on its own, so it is red.";
    if (s.code === 500) return "Only a 2xx counts as responding.";
    const r = p.report;
    if (!r.json) return "No valid JSON. Any 2xx is enough to be responding.";
    if (t.cut) return `Cut at ${TIP_MAX} characters, the limit of a Windows tooltip.`;
    if (r.level === "unknown") return `“${r.raw.slice(0, 16)}” is not ok, warn or fail, so it is gray.`;
    if (r.clipped) return "Each line is cut at 60 characters.";
    if (t.dropped) return "The tooltip shows three lines at most.";
    if (!r.level) return "Without status, a 2xx is enough to be responding.";
    return "Edit it: the icon and the tooltip follow.";
  }

  /** Centers `box` over the icon of `s` and keeps it inside the bar. */
  function place(box, s) {
    const a = s.button.getBoundingClientRect();
    const b = bar.getBoundingClientRect();
    const left = a.left + a.width / 2 - b.left - box.offsetWidth / 2;
    box.style.left = `${Math.max(0, Math.min(left, b.width - box.offsetWidth))}px`;
  }

  function render() {
    const size = small.matches ? 20 : 24;
    const actual = Math.round(16 * devicePixelRatio);
    for (const s of servers) {
      const p = phase(s);
      const d = dot(p);
      s.tip = tooltip(s.name, p);
      s.button.hidden = s.mini.hidden = s.hidden;
      s.button.classList.toggle("on", s === selected);
      s.button.setAttribute("aria-label", s.tip.text.replaceAll("\n", ". "));
      const rings = s.hidden ? 0 : trayWallpaper.strength(p);
      if (!s.rings) s.rings = { before: rings, after: rings, tint: d };
      else if (s.dot !== d || s.rings.after !== rings) wave(s, s.hidden ? "gray" : d, rings);
      const key = `${d} ${size} ${actual}`;
      if (s.key !== key) {
        paint($("canvas", s.button), s.shape, size, d);
        paint(s.mini, s.shape, actual, d);
        if (s.key && s.dot !== d) {
          const ring = $(".ring", s.button);
          ring.style.setProperty("--c", `var(--${d})`);
          ring.classList.remove("go");
          void ring.offsetWidth;
          ring.classList.add("go");
        }
        Object.assign(s, { key, dot: d });
      }
    }
    $("#zoom").textContent = $("canvas", tray).offsetWidth / size || 4;

    const p = phase(selected);
    for (const i of form.elements.code) {
      i.checked = Number(i.value) === selected.code;
      i.disabled = Boolean(selected.starting);
    }
    $("[data-name]", form).textContent = selected.name;
    $("[data-url]", form).textContent = `localhost:${selected.port}/health`;
    if (body.value !== selected.body) body.value = selected.body;
    body.readOnly = selected.code !== 200 || Boolean(selected.starting);
    note.textContent = `${explain(selected, p, selected.tip)} `;
    if (selected.code !== 200 && !selected.starting) {
      const again = selected.code === 500 ? restart : start;
      note.append(el("button", { type: "button", textContent: again === start ? "Start it" : "Restart it", onclick: () => again(selected) }));
    }
    $("#count").textContent = `${selected.tip.text.length}/${TIP_MAX}`;

    const shown = hovered ?? selected;
    tip.hidden = shown.hidden || !menu.hidden || !balloon.hidden;
    if (!tip.hidden) {
      tip.textContent = shown.tip.text;
      place(tip, shown);
    }
    announce(selected.tip.text);
    if (opened) draw(opened);
  }

  let announced = "";
  let announceTimer;
  function announce(text) {
    if (text === announced) return;
    const first = !announced;
    announced = text;
    clearTimeout(announceTimer);
    if (!first) announceTimer = setTimeout(() => ($("#live").textContent = text), 700);
  }

  const select = (s) => {
    selected = s;
    render();
  };

  // --- Click: the server opens in the browser --------------------------------------------------
  function draw(s) {
    const p = phase(s);
    const view = p.is === "up" ? "up" : s.code === 500 && !s.starting ? "error" : p.is;
    if (win.dataset.view === s.name + view) return;
    win.dataset.view = s.name + view;
    $("#window-url").textContent = `localhost:${s.port}`;
    const page = $("#window-page");
    if (view === "up") page.innerHTML = PAGES[s.name];
    else if (view === "error") page.innerHTML = "<h3>500</h3><p>The server answered with an error.</p>";
    else {
      page.innerHTML = `<h3>${view === "starting" ? "Starting…" : "Nothing is answering here"}</h3>`;
      if (view !== "starting")
        page.append(el("p", { textContent: `The icon said so before you clicked: ${word(p)}.` }), el("button", { type: "button", textContent: "Start it", onclick: () => start(s) }));
    }
  }

  function open(s) {
    closeMenu();
    const fresh = win.hidden;
    opened = s;
    select(s);
    win.hidden = false;
    if (fresh) $("#window-close").focus({ preventScroll: true });
  }

  function closeWindow() {
    const s = opened;
    opened = null;
    win.hidden = true;
    win.dataset.view = "";
    (s.hidden ? selected : s).button.focus({ preventScroll: true });
  }
  $("#window-close").onclick = closeWindow;

  // --- Right click: the menu -------------------------------------------------------------------
  function showMenu(s) {
    closeMenu();
    hovered = null;
    menuFor = s;
    const item = (text, run) =>
      el("button", {
        type: "button",
        role: "menuitem",
        tabIndex: -1,
        textContent: text,
        ariaDisabled: run ? null : "true",
        onclick: () => {
          if (!run) return;
          closeMenu();
          s.button.focus({ preventScroll: true });
          run(s);
        },
      });
    const runs = [open, null, start, restart, stop, null, null, login, null, quit];
    menu.replaceChildren(...menuTexts(s.name, s.start, s.login).map((text, i) => (text ? item(text, runs[i]) : el("hr"))));
    menu.setAttribute("aria-label", s.name);
    menu.hidden = false;
    balloon.hidden = true;
    s.button.setAttribute("aria-expanded", "true");
    select(s);
    place(menu, s);
    $("button", menu).focus({ preventScroll: true });
  }

  function closeMenu() {
    if (!menuFor) return false;
    menuFor.button.setAttribute("aria-expanded", "false");
    menuFor = null;
    menu.hidden = true;
    render();
    return true;
  }

  menu.addEventListener("keydown", (e) => {
    const items = [...menu.querySelectorAll("button:not([aria-disabled])")];
    const at = items.indexOf(document.activeElement);
    const to = { ArrowDown: (at + 1) % items.length, ArrowUp: (at - 1 + items.length) % items.length, Home: 0, End: items.length - 1 }[e.key];
    if (to !== undefined) {
      e.preventDefault();
      items[to].focus();
    } else if (e.key === "Tab") {
      e.preventDefault();
      const { button } = menuFor;
      closeMenu();
      button.focus();
    }
  });
  menu.addEventListener("contextmenu", (e) => e.preventDefault());
  addEventListener("pointerdown", (e) => {
    if (menuFor && !menu.contains(e.target)) closeMenu();
  });
  addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (menuFor) {
      const { button } = menuFor;
      closeMenu();
      button.focus();
    } else if (opened) closeWindow();
  });

  // --- The icons -------------------------------------------------------------------------------
  for (const s of servers) {
    s.mini = el("canvas");
    s.button = el("button", { type: "button" }, el("canvas"), el("span", { className: "ring" }));
    s.button.setAttribute("aria-haspopup", "menu");
    s.button.setAttribute("aria-expanded", "false");
    tray.append(s.button);
    $("#actual").append(s.mini);

    let dwell;
    let hold;
    let held = false;
    s.button.addEventListener("pointerenter", (e) => {
      if (e.pointerType !== "mouse" || menuFor) return;
      hovered = s;
      render();
      // Passing over an icon on the way to the editor must not change what is being edited.
      if (document.activeElement !== body) dwell = setTimeout(() => select(s), DWELL);
    });
    s.button.addEventListener("pointerleave", () => {
      clearTimeout(dwell);
      clearTimeout(hold);
      if (hovered !== s) return;
      hovered = null;
      render();
    });
    // Windows opens the menu after a long press. Not every mobile browser reports one.
    s.button.addEventListener("pointerdown", (e) => {
      held = false;
      if (e.pointerType !== "mouse")
        hold = setTimeout(() => {
          held = true;
          if (menuFor !== s) showMenu(s);
        }, HOLD);
    });
    for (const type of ["pointerup", "pointercancel"]) s.button.addEventListener(type, () => clearTimeout(hold));
    s.button.addEventListener("click", () => {
      clearTimeout(dwell);
      if (!held) open(s);
      held = false;
    });
    s.button.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      clearTimeout(dwell);
      if (menuFor !== s) showMenu(s);
    });
    s.button.addEventListener("focus", () => {
      if (s.button.matches(":focus-visible")) select(s);
    });
    s.button.addEventListener("keydown", (e) => {
      if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
        e.preventDefault();
        showMenu(s);
      }
      const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
      if (!step) return;
      e.preventDefault();
      const visible = servers.filter((x) => !x.hidden);
      visible[(visible.indexOf(s) + step + visible.length) % visible.length].button.focus();
    });
  }

  // --- The answer ------------------------------------------------------------------------------
  form.addEventListener("submit", (e) => e.preventDefault());
  body.addEventListener("input", () => {
    selected.body = body.value;
    render();
  });
  for (const i of form.elements.code)
    i.addEventListener("change", () => {
      selected.code = Number(i.value);
      selected.stopped = false;
      render();
    });
  form.addEventListener("click", (e) => {
    const value = e.target.closest("[data-status]")?.dataset.status;
    if (!value || selected.starting) return;
    const field = /("status"\s*:\s*)"(?:[^"\\]|\\.)*"/;
    selected.code = 200;
    if (report(selected.body).json && field.test(selected.body)) selected.body = selected.body.replace(field, `$1"${value}"`);
    else selected.body = json({ status: value, text: "2 jobs waiting" });
    render();
  });

  // --- The rest of the page --------------------------------------------------------------------
  const cases = $("#cases");
  const press = $("#press");
  press.onclick = () => {
    const stopped = cases.classList.toggle("stopped");
    press.textContent = stopped ? "Start over" : "Stop";
    for (const n of cases.querySelectorAll(".end")) n.ariaHidden = String(!stopped);
  };
  press.removeAttribute("aria-pressed");
  for (const n of cases.querySelectorAll(".end")) n.ariaHidden = "true";

  for (const b of document.querySelectorAll("[data-copy]")) {
    b.setAttribute("aria-live", "polite");
    b.onclick = async () => {
      const source = document.getElementById(b.dataset.copy);
      try {
        await navigator.clipboard.writeText(source.textContent);
        b.textContent = "Copied";
      } catch {
        getSelection().selectAllChildren(source);
        b.textContent = "Ctrl+C";
      }
      setTimeout(() => (b.textContent = "Copy"), 1800);
    };
  }
  $("#hero-install code").textContent = $("#install").textContent;

  for (const c of document.querySelectorAll("canvas[data-icon]")) paint(c, c.dataset.icon, c.width, c.dataset.dot);

  function tick() {
    const now = new Date();
    const time = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    for (const c of document.querySelectorAll(".clock")) c.textContent = `${time}\n${now.toLocaleDateString()}`;
    setTimeout(tick, 60_000 - (now % 60_000));
  }
  tick();

  document.documentElement.classList.add("js");
  for (const n of [form, press, $("#hero-install")]) n.hidden = false;
  render();
  layoutWall();
  const again = () => {
    render();
    layoutWall();
  };
  addEventListener("resize", again);
  document.fonts?.ready.then(again);

  // The small desktop that explains how to drag the icon.
  const drag = $(".drag");
  const corner = trayWallpaper($(".wall", drag), () => ({
    width: drag.clientWidth, height: $(".strip", drag).offsetTop, cell: 3, center: within($(".strip canvas", drag), drag), quiet: [],
  }));
  corner.layout();
  corner.draw(servers.map(() => ({ before: 1, after: 1, tint: "ok" })));
})();
