// The taskbar on the page. It follows the rules of src/main.rs: same phases, same menu, same texts.
(() => {
  const tr = (en, es) => globalThis.document?.documentElement.lang === "es" ? es : en;
  const { report, dot, word, tooltip, TIP_MAX } = trayStatus;
  const $ = (q, el = document) => el.querySelector(q);
  const el = (tag, props, ...kids) => {
    const n = Object.assign(document.createElement(tag), props);
    n.append(...kids);
    return n;
  };
  function projectIcon(shape) {
    const svg = $(".brand .project-icon").cloneNode(true);
    svg.removeAttribute("data-dot");
    $("use", svg).setAttribute("href", "#icon-" + shape);
    return svg;
  }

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
    server("notes", "notes", 3000, "node server.js", json({ status: "ok", text: tr("Synced 2 min ago", "Sincronizado hace 2 min") })),
    server("shop", "shop", 5173, "bun run dev", json({ status: "warn", text: tr("2 jobs waiting", "2 tareas en espera"), lines: [tr("Last backup: yesterday", "Última copia: ayer")] })),
    server("docs", "neutral", 4321, "node docs.js", json({ status: "fail", text: tr("Search index is missing", "Falta el índice de búsqueda") })),
    server("photos", "photos", 8000, "python app.py", json({ status: "ok", text: tr("Up to date", "Al día") }), { code: 0, stopped: true }),
  ];

  // Small, read-only pages served by the four example projects.
  const PAGES = {
    shop: `<div class="orders">
      <div class="sales">
        <div>${tr("Today · 3 orders", "Hoy · 3 pedidos")}<h3>$248.00</h3></div>
        <svg viewBox="0 0 180 48" aria-hidden="true">
          <path fill="#f5a32e20" d="M0 40 18 34 32 38 57 20 82 29 105 12 128 20 153 9 175 5V48H0Z"/>
          <path fill="none" stroke="#f5a32e" stroke-width="2" d="M0 40 18 34 32 38 57 20 82 29 105 12 128 20 153 9 175 5"/>
          <circle cx="175" cy="5" r="3" fill="#ffd291"/>
        </svg>
      </div>
      <ul>
        <li><svg viewBox="0 0 24 24"><path d="M8 3h8l4 10H4ZM12 13v8m-5 0h10"/></svg>${tr("Walnut lamp", "Lámpara de nogal")}<span>${tr("Packed", "Embalado")}</span></li>
        <li><svg viewBox="0 0 24 24"><path d="M5 3h14v18H5zM9 3v18m3-13h4"/></svg>${tr("Linen notebook", "Libreta de lino")}<span>${tr("Waiting", "En espera")}</span></li>
        <li><svg viewBox="0 0 24 24"><path d="M3 6h14v10q0 4-4 4H7q-4 0-4-4ZM17 8h2a3 3 0 0 1 0 6h-2"/></svg>${tr("Ceramic mug", "Taza de cerámica")}<span>${tr("Waiting", "En espera")}</span></li>
      </ul>
    </div>`,
    notes: `<div class="notebook">
      <aside>${tr("Today", "Hoy")}<span>${tr("Garden", "Jardín")}</span>${tr("Books", "Libros")}<br>${tr("Groceries", "Compras")}</aside>
      <div><small>${tr("FRIDAY &nbsp; / &nbsp; PERSONAL", "VIERNES &nbsp; / &nbsp; PERSONAL")}</small><h3>${tr("In the garden", "En el jardín")}</h3>
      <ul><li>${tr("Plant basil", "Plantar albahaca")}</li><li>${tr("Water the herbs", "Regar las hierbas")}</li><li>${tr("Pick tomatoes", "Cosechar tomates")}</li></ul></div>
    </div>`,
    docs: `<div class="manual">
      <code>${tr("GUIDES &nbsp; / &nbsp; API", "GUÍAS &nbsp; / &nbsp; API")}</code><h3>${tr("Quickstart", "Inicio rápido")}</h3>
      <p>${tr("Fetch the latest posts.", "Consultá las publicaciones más recientes.")}</p>
      <pre><code><em>GET</em> /api/posts
<span>200 OK</span>  application/json</code></pre>
    </div>`,
    photos: `<div class="album">
      <h3>${tr("Field trips", "Excursiones")}</h3>
      <div class="prints" aria-hidden="true">
        <svg viewBox="0 0 100 140" preserveAspectRatio="xMidYMid slice">
          <rect width="100" height="140" fill="#f5c68b"/><circle cx="62" cy="43" r="22" fill="#fff2cc"/>
          <path fill="#dc844d" d="M0 65 29 44 68 84 100 54V140H0Z"/>
          <path fill="#963c30" d="M0 98 38 87 100 62V140H0Z"/><path fill="#45262b" d="M0 80Q62 98 100 132V140H0Z"/>
        </svg>
        <svg viewBox="0 0 100 140" preserveAspectRatio="xMidYMid slice">
          <rect width="100" height="140" fill="#ded7cd"/><path fill="#827a85" d="M0 59 13 49 25 55 54 14 89 63 100 42V140H0Z"/>
          <path fill="white" d="M29 49 54 14 82 53 56 36 50 42 46 37Z"/>
          <path fill="#514b58" d="M0 53 31 87 75 65 100 72V140H0Z"/><path fill="#252328" d="M0 115 44 95 87 88 100 78V140H0Z"/>
        </svg>
        <svg viewBox="0 0 100 140" preserveAspectRatio="xMidYMid slice">
          <rect width="100" height="140" fill="#e4d8a0"/><circle fill="#ffffed" cx="28" cy="35" r="15"/>
          <path fill="#a6a265" d="M0 70Q50 78 100 18V140H0Z"/><path fill="#6d723e" d="M0 46Q25 52 100 110V140H0Z"/>
          <path fill="#353e21" d="M0 132Q43 74 100 78V140H0Z"/>
        </svg>
      </div></div>`,
  };

  // The start-at-login item of each system: src/ui/*.rs, AT_LOGIN.
  const AT_LOGIN = { win: tr("Show when Windows starts", "Mostrar al iniciar Windows"), mac: tr("Open at login", "Abrir al iniciar sesión"), linux: tr("Show at login", "Mostrar al iniciar sesión") };
  /** The program's menu, top to bottom. `null` is a line. */
  const menuTexts = (name, start, login) => [
    `${tr("Open ", "Abrir ")}${name}`, null, tr("Start", "Iniciar"), tr("Restart", "Reiniciar"), tr("Stop", "Detener"), `${tr("Runs: ", "Ejecuta: ")}${start}`, null,
    `${login ? "✓ " : ""}${AT_LOGIN[trayOs.get()]}`, null, tr("Close trayserve", "Cerrar trayserve"),
  ];
  globalThis.trayDemo = { json, PAGES, menuTexts, projectIcon };

  const [tray, tip, menu, balloon, win, form, body, note, gone, bar] = [
    "#tray", "#tip", "#menu", "#balloon", "#window", "#answer", "#body", "#note", "#gone", ".bar-in",
  ].map((q) => $(q));
  let selected = servers[1];
  let hovered = null;
  let menuFor = null;
  let opened = null;

  // --- The wallpaper ---------------------------------------------------------------------------
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const within = (n, box) => {
    const [a, b] = [n.getBoundingClientRect(), box.getBoundingClientRect()];
    return [a.left + a.width / 2 - b.left, a.top + a.height / 2 - b.top];
  };
  // The rings spread over the screen of the monitor, from the icons.
  const screen = $(".screen");
  const wall = trayWallpaper($(".wall", screen), () => ({
    width: screen.clientWidth,
    height: screen.clientHeight,
    cell: 4,
    center: within(tray, screen),
    quiet: [],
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
      Object.assign(s.rings, { since: now, at: within(s.button, screen) });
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

  new IntersectionObserver(([e]) => (deskVisible = e.isIntersecting)).observe(screen);

  // --- The program's worker -------------------------------------------------------------------
  function phase(s) {
    if (s.code === 200 && !s.starting) {
      s.stopped = false;
      s.seenUp = true;
      return { is: "up", report: report(s.body) };
    }
    if (s.starting) return { is: "starting" };
    if (s.stopped) return { is: "stopped" };
    return { is: "down", red: s.seenUp, detail: s.code ? tr(`answers HTTP ${s.code}, only 2xx counts`, `responde HTTP ${s.code}, solo cuenta 2xx`) : undefined };
  }

  // Like the program: a notification when a server starts, restarts or stops (notify = true).
  const NOTE = 2600;

  function start(s, again) {
    if (s.code === 200 && !s.starting) return say(s, tr("It is already responding.", "Ya está respondiendo."));
    // Every server here was started by its icon, so one that fails is still remembered.
    if (s.code === 500 || s.starting) return say(s, `${tr("It was already started and still runs: process ", "Ya está en marcha el proceso ")}${s.pid}${tr(". Use Restart or Stop.", ". Usá Reiniciar o Detener.")}`);
    s.stopped = false;
    s.pid = newPid();
    s.starting = setTimeout(() => {
      s.starting = 0;
      s.code = 200;
      say(s, again ? tr("Restarted.", "Se reinició.") : tr("Started.", "Se inició."), NOTE);
    }, START_TIME);
    render();
  }

  function stop(s, quiet) {
    if (s.code === 0 && !s.starting) return say(s, `${tr("Nothing is listening on port ", "Ningún proceso escucha en el puerto ")}${s.port}.`);
    clearTimeout(s.starting);
    Object.assign(s, { starting: 0, code: 0, stopped: true });
    if (quiet === true) render();
    else say(s, tr("Stopped.", "Se detuvo."), NOTE);
  }

  function restart(s) {
    stop(s, true);
    start(s, true);
  }

  // The real menu only toggles its check.
  function login(s) {
    s.login = !s.login;
  }

  function quit(s) {
    s.hidden = true;
    if (hovered === s) hovered = null;
    if (selected === s) selected = servers.find((x) => !x.hidden) ?? s;
    gone.hidden = false;
    $("span", gone).textContent = `${tr("The icon of ", "El ícono de ")}${s.name}${tr(" is closed. ", " está cerrado. ")}${s.code ? tr("Its server keeps running.", "El servidor sigue activo.") : tr("Its server was not running.", "El servidor estaba detenido.")}`;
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
  function say(s, text, ms = 5000) {
    balloon.replaceChildren(el("b", { textContent: s.name }), text);
    balloon.hidden = false;
    clearTimeout(balloonTimer);
    balloonTimer = setTimeout(() => {
      balloon.hidden = true;
      render();
    }, ms);
    render();
  }

  // --- Drawing --------------------------------------------------------------------------------
  function explain(s, p, t) {
    if (p.is === "starting") return tr("Starting… Waiting for a 2xx response.", "Iniciando… Esperando una respuesta 2xx.");
    if (p.is === "stopped") return tr("Server stopped.", "Servidor detenido.");
    if (s.code === 0) return tr("Server unavailable.", "Servidor no disponible.");
    if (s.code === 500) return tr("Expected a 2xx response.", "Se esperaba una respuesta 2xx.");
    const r = p.report;
    if (!r.json) return tr("No valid JSON. Any 2xx is enough to be responding.", "El JSON no es válido. Cualquier respuesta 2xx indica que está activo.");
    if (t.cut) return `${tr("Cut at ", "El mensaje se corta a los ")}${TIP_MAX}${tr(" characters", " caracteres")}${trayOs.get() === "win" ? tr(", the limit of a Windows tooltip", ", el límite de Windows") : ""}.`;
    if (r.level === "unknown") return `“${r.raw.slice(0, 16)}” is not ok, warn or fail, so it is gray.`;
    if (r.clipped) return tr("Each line is cut at 60 characters.", "Cada línea se corta a los 60 caracteres.");
    if (t.dropped) return tr("The tooltip shows three lines at most.", "El mensaje muestra hasta tres líneas.");
    if (!r.level) return tr("Without status, a 2xx is enough to be responding.", "Si falta status, una respuesta 2xx indica que está activo.");
    return tr("Edit JSON to update the tooltip.", "Editá el JSON para actualizar el mensaje.");
  }

  /** Centers `box` over the icon of `s` and keeps it inside the bar. */
  function place(box, s) {
    const a = s.button.getBoundingClientRect();
    const b = bar.getBoundingClientRect();
    const left = a.left + a.width / 2 - b.left - box.offsetWidth / 2;
    box.style.left = `${Math.max(0, Math.min(left, b.width - box.offsetWidth))}px`;
  }

  function render() {
    for (const s of servers) {
      const p = phase(s);
      const d = dot(p);
      s.tip = tooltip(s.name, p);
      s.button.hidden = s.project.disabled = s.hidden;
      s.project.setAttribute("aria-pressed", String(s === opened));
      s.project.setAttribute("aria-label", `${tr("Open ", "Abrir ")}${s.name}, localhost:${s.port}, ${s.hidden ? tr("icon closed", "ícono cerrado") : word(p)}`);
      s.button.classList.toggle("on", s === selected);
      s.button.setAttribute("aria-label", s.tip.text.replaceAll("\n", ". "));
      const rings = s.hidden ? 0 : trayWallpaper.strength(p);
      if (!s.rings) s.rings = { before: rings, after: rings, tint: d };
      else if (s.dot !== d || s.rings.after !== rings) wave(s, s.hidden ? "gray" : d, rings);
      if (s.dot !== d) {
        s.project.dataset.dot = s.button.dataset.dot = d;
        if (s.dot) {
          const ring = $(".ring", s.button);
          ring.style.setProperty("--c", `var(--${d})`);
          ring.classList.remove("go");
          void ring.offsetWidth;
          ring.classList.add("go");
        }
        s.dot = d;
      }
    }

    const p = phase(selected);
    for (const i of form.elements.code) {
      i.checked = Number(i.value) === selected.code;
      i.disabled = Boolean(selected.starting);
    }
    for (const b of form.querySelectorAll("[data-status]")) {
      b.setAttribute("aria-pressed", String(p.report?.raw === b.dataset.status));
      b.disabled = Boolean(selected.starting);
    }
    $("[data-name]", form).textContent = selected.name;
    $("[data-url]", form).textContent = `localhost:${selected.port}/health`;
    if (body.value !== selected.body) body.value = selected.body;
    body.readOnly = selected.code !== 200 || Boolean(selected.starting);
    note.textContent = `${explain(selected, p, selected.tip)} `;
    if (selected.code !== 200 && !selected.starting) {
      const again = selected.code === 500 ? restart : start;
      note.append(el("button", { type: "button", textContent: again === start ? tr("Start it", "Iniciar") : tr("Restart it", "Reiniciar"), onclick: () => again(selected) }));
    }
    $("#count").textContent = `${selected.tip.text.length}/${TIP_MAX}`;

    renderTip();
    announce(selected.tip.text);
    if (opened) {
      $("#window-icon").dataset.dot = opened.dot;
      draw(opened);
    }
  }

  function renderTip() {
    const shown = hovered ?? selected;
    const inspecting = hovered || !opened || form.contains(document.activeElement) || shown.button.matches(":focus-visible");
    tip.hidden = !inspecting || shown.hidden || !menu.hidden || !balloon.hidden;
    if (!tip.hidden) {
      tip.textContent = shown.tip.text;
      place(tip, shown);
    }
  }

  let announced = "";
  let announceTimer;
  function announce(text) {
    if (text === announced) return;
    const first = !announced;
    announced = text;
    clearTimeout(announceTimer);
    if (!first && !screen.querySelector(".cursor.on")) announceTimer = setTimeout(() => ($("#live").textContent = text), 700);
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
    $("#window-icon use").setAttribute("href", "#icon-" + s.shape);
    $("#window-name").textContent = s.name;
    $("#window-url").textContent = `localhost:${s.port}`;
    const page = $("#window-page");
    page.scrollTop = 0;
    if (view === "up") page.innerHTML = PAGES[s.name];
    else if (view === "error") page.innerHTML = `<h3>500</h3><p>${tr("The server answered with an error.", "El servidor respondió con un error.")}</p>`;
    else {
      page.innerHTML = `<h3>${view === "starting" ? tr("Starting…", "Iniciando…") : tr("Nothing is answering here", "Acá no responde nada")}</h3>`;
      if (view !== "starting")
        page.append(el("p", { textContent: `${s.name}${tr(" is ", ": ")}${word(p)}.` }), el("button", { type: "button", textContent: tr("Start it", "Iniciar"), onclick: () => start(s) }));
    }
  }

  function open(s, quiet) {
    closeMenu();
    const changed = s !== opened;
    hovered = null;
    opened = s;
    select(s);
    win.hidden = false;
    if (changed && !still.matches) {
      win.getAnimations().forEach((a) => a.cancel());
      const [x, y] = within(s.button, win);
      win.style.transformOrigin = `${x}px ${y}px`;
      win.animate([{ transform: "scale(.72)", opacity: 0 }, { transform: "scale(1)", opacity: 1 }],
        { duration: 320, easing: "cubic-bezier(.2,.8,.22,1)" });
    }
    if (!quiet) {
      $("#window-close").focus({ preventScroll: true });
      screen.scrollIntoView({ block: "nearest" });
    }
  }

  function closeWindow() {
    const s = opened;
    if (!s) return;
    opened = null;
    win.hidden = true;
    win.dataset.view = "";
    render();
    (s.hidden ? selected : s).button.focus({ preventScroll: true });
  }
  $("#window-close").onclick = () => closeWindow();

  // --- Right click: the menu -------------------------------------------------------------------
  function showMenu(s, quiet) {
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
        onclick: (e) => {
          if (!run) return;
          closeMenu();
          if (e.isTrusted) s.button.focus({ preventScroll: true });
          run(s);
        },
      });
    // Grayed like src/app.rs menu(): every server here was started by its icon, so it is "ours"
    // while it runs, even when it answers 500.
    const ours = Boolean(s.starting) || s.code !== 0;
    const up = s.code === 200 && !s.starting;
    const runs = [open, null, !(up || ours) && start, ours && restart, ours && stop, null, null, login, null, quit];
    menu.replaceChildren(...menuTexts(s.name, s.start, s.login).map((text, i) => (text ? item(text, runs[i] || null) : el("hr"))));
    menu.setAttribute("aria-label", s.name);
    menu.hidden = false;
    balloon.hidden = true;
    s.button.setAttribute("aria-expanded", "true");
    select(s);
    place(menu, s);
    if (!quiet) $("button", menu).focus({ preventScroll: true });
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
    if (e.key !== "Escape" || !screen.contains(e.target)) return;
    if (menuFor) {
      const { button } = menuFor;
      closeMenu();
      button.focus();
    } else if (opened) closeWindow();
  });

  // --- The icons -------------------------------------------------------------------------------
  for (const s of servers) {
    s.project = el("button", { type: "button", onclick: () => open(s) },
      projectIcon(s.shape), el("strong", { textContent: s.name }), el("code", { textContent: `:${s.port}` }));
    $("#projects").append(s.project);
    s.button = el("button", { type: "button" }, projectIcon(s.shape), el("span", { className: "ring" }));
    s.button.setAttribute("aria-haspopup", "menu");
    s.button.setAttribute("aria-expanded", "false");
    tray.append(s.button);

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
    s.button.addEventListener("blur", () => requestAnimationFrame(renderTip));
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
  form.addEventListener("focusin", renderTip);
  form.addEventListener("focusout", () => requestAnimationFrame(renderTip));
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
    else selected.body = json({ status: value, text: tr("2 jobs waiting", "2 tareas en espera") });
    render();
  });

  // --- The rest of the page --------------------------------------------------------------------
  for (const b of document.querySelectorAll("[data-copy]")) {
    const label = $("span", b);
    const original = label.textContent;
    const icon = $("use", b);
    let reset;
    b.setAttribute("aria-live", "polite");
    b.onclick = async () => {
      const source = document.getElementById(b.dataset.copy);
      try {
        await navigator.clipboard.writeText(source.textContent);
        icon.setAttribute("href", "#check");
        label.textContent = tr("Copied", "Copiado");
      } catch {
        getSelection().selectAllChildren(source);
        label.textContent = trayOs.get() === "mac" ? "⌘C" : "Ctrl+C";
      }
      clearTimeout(reset);
      reset = setTimeout(() => {
        label.textContent = original;
        icon.setAttribute("href", "#copy");
      }, 1800);
    };
  }
  $("#hero-install code").textContent = $("#install").textContent;

  // The clock of the monitor reads like the system it shows.
  let tickTimer;
  function tick() {
    const now = new Date();
    const time = now.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const mac = `${now.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" })}  ${time}`;
    for (const c of document.querySelectorAll(".clock"))
      c.textContent = c.closest(".screen") && trayOs.get() === "mac" ? mac : `${time}\n${now.toLocaleDateString()}`;
    clearTimeout(tickTimer);
    tickTimer = setTimeout(tick, 60_000 - (now % 60_000));
  }
  tick();

  document.documentElement.classList.add("js");
  for (const n of [form, $("#projects"), $("#hero-install"), $(".prompt")]) n.hidden = false;
  // For the guide that plays the demo by itself (guide.js).
  Object.assign(globalThis.trayDemo, {
    servers, open, showMenu, closeMenu, menu,
    hover: (s) => ((hovered = s), render()),
    current: () => opened,
  });
  open(selected, true);
  layoutWall();
  const again = () => {
    render();
    layoutWall();
  };
  new ResizeObserver(again).observe(screen);
  document.fonts?.ready.then(again);

  // The small desktop that explains how to drag the icon.
  const drag = $(".drag");
  const corner = trayWallpaper($(".wall", drag), () => ({
    width: drag.clientWidth, height: $(".strip", drag).offsetTop, cell: 3, center: within($(".strip .project-icon", drag), drag), quiet: [],
  }));
  const drawCorner = () => {
    if (!drag.clientWidth) return;
    corner.layout();
    corner.draw(servers.map(() => ({ before: 1, after: 1, tint: "ok" })));
  };
  drawCorner();

  // The system buttons, over the monitor and in "Add it to a project". Only Windows shows the
  // small desktop, which has no size while hidden.
  const pressed = () => {
    for (const b of document.querySelectorAll(".oses button")) b.ariaPressed = String(b.dataset.pick === trayOs.get());
  };
  for (const o of document.querySelectorAll(".oses")) {
    o.onclick = (e) => {
      const os = e.target.closest("[data-pick]")?.dataset.pick;
      if (os) trayOs.set(os);
    };
    o.hidden = false;
  }
  addEventListener("trayos", () => {
    closeMenu();
    pressed();
    tick();
    again();
    drawCorner();
  });
  pressed();
})();
