// The links at the end of the page are watched like the servers of trayserve: each dot is the real
// answer of the site behind it, and the wave of the wallpaper leaves its icon when the answer changes.
(() => {
  const end = document.querySelector(".ts-end");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const tr = (en, es) => (document.documentElement.lang === "es" ? es : en);
  const DOT = { ok: "#c4ea2a", warn: "#f5a32e", fail: "#ff4357", gray: "#8b8f94" };
  const EVERY = 4000; // the same site is not asked again before this

  // Drawings of 32x32, the size of an icon in the tray, in the grays of the example projects.
  const g = (v) => `rgb(${v} ${v} ${v})`;
  const box = (c, v, x, y, w, h, r = 0) => { c.fillStyle = g(v); c.beginPath(); c.roundRect(x, y, w, h, r); c.fill(); };
  const line = (c, v, w, ...dots) => { c.strokeStyle = g(v); c.lineWidth = w; c.lineJoin = c.lineCap = "round"; c.beginPath(); dots.forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y))); c.stroke(); };
  const ICONS = {
    docs(c) { box(c, 0xec, 4, 1, 24, 30, 3); box(c, 0xb4, 4, 1, 5, 30, 2); for (const [y, w] of [[8, 12], [13, 12], [18, 7]]) box(c, 0x4a, 12, y, w, 2.6, 1); },
    code(c) { box(c, 0x55, 1, 3, 30, 26, 4); line(c, 0xf2, 3, [12, 10], [6.5, 16], [12, 22]); line(c, 0xf2, 3, [20, 10], [25.5, 16], [20, 22]); },
    get(c) { line(c, 0xec, 5, [16, 4], [16, 18]); line(c, 0xec, 5, [9, 12.5], [16, 19.5], [23, 12.5]); box(c, 0xb4, 3, 25, 26, 5, 2); },
    npm(c) { box(c, 0xec, 2, 2, 28, 28, 2); box(c, 0x26, 7, 8, 18, 17); box(c, 0xec, 15.5, 12.5, 5, 13); },
    agent(c) { box(c, 0xb4, 14.5, 1, 3, 7, 1); box(c, 0xb4, 3, 7, 26, 22, 6); box(c, 0x26, 7, 12, 18, 10, 4); box(c, 0xf2, 10, 14.5, 4, 5, 1.5); box(c, 0xf2, 18, 14.5, 4, 5, 1.5); },
    heart(c) { c.fillStyle = g(0xec); c.beginPath(); c.moveTo(16, 29); c.bezierCurveTo(-8, 13, 6, -3, 16, 8); c.bezierCurveTo(26, -3, 40, 13, 16, 29); c.fill(); },
    cup(c) { c.strokeStyle = g(0xb4); c.lineWidth = 3.4; c.beginPath(); c.arc(23, 14, 5.4, 0, 7); c.stroke(); box(c, 0xec, 2, 6, 21, 19, 5); box(c, 0x8a, 6, 10, 13, 3, 1.5); },
    mail(c) { box(c, 0xec, 1, 5, 30, 22, 3); line(c, 0x4a, 2.6, [4, 9], [16, 18], [28, 9]); },
    me() {},
  };

  const links = [...end.querySelectorAll(".ts-bar a")].map((a) => ({ a, canvas: a.querySelector("canvas"), icon: a.dataset.icon, name: a.querySelector("span").textContent, watch: a.protocol.startsWith("http"), is: "gray", asked: -EVERY, ms: 0, since: undefined, before: 0, after: 0 }));
  const face = new Image();

  function paint(link) {
    const c = link.canvas.getContext("2d");
    c.clearRect(0, 0, 32, 32);
    if (link.icon !== "me") ICONS[link.icon](c);
    else if (face.complete && face.naturalWidth) { c.imageSmoothingEnabled = false; c.drawImage(face, 0, 0, 32, 32); }
    if (!link.watch) return;
    // The dot of src/icon.rs: a fifth of the icon, with a dark rim.
    for (const [r, color] of [[8.4, "rgb(16 16 16 / .92)"], [6.4, DOT[link.is]]]) { c.fillStyle = color; c.beginPath(); c.arc(23.6, 23.6, r, 0, 7); c.fill(); }
  }

  // The wallpaper of the desktop above. Nothing is drawn while nothing changes.
  const canvas = end.querySelector(".ts-wall");
  const wall = trayWallpaper(canvas, () => {
    const bar = end.querySelector(".ts-bar").offsetTop;
    return { width: end.clientWidth, height: bar, cell: end.clientWidth > 760 ? 5 : 3, center: [end.clientWidth / 2, bar], quiet: [] };
  });
  let frame = 0;
  let near = false;
  const at = (link) => { const [r, e] = [link.canvas.getBoundingClientRect(), end.getBoundingClientRect()]; return [r.left - e.left + r.width / 2, r.top - e.top]; };
  function draw(now) {
    frame = 0;
    let moving = false;
    wall.draw(links.map((link) => {
      const age = link.since === undefined ? undefined : (now - link.since) / 1000;
      if (age === undefined || age >= trayWallpaper.WAVE) { link.since = undefined; return { before: link.after, after: link.after, tint: link.is }; }
      moving = true;
      return { before: link.before, after: link.after, tint: link.is, age: Math.max(0, age), at: link.at };
    }));
    if (moving && near) frame = requestAnimationFrame(draw);
  }
  const wave = (link) => { if (!still.matches) { link.since = performance.now(); link.at = at(link); } if (near) frame ||= requestAnimationFrame(draw); };

  function set(link, is, text) {
    link.text = text;
    if (link.is !== is || is === "ok") {
      link.before = link.after;
      link.after = is === "ok" ? 1 : 0;
      link.is = is;
      paint(link);
      wave(link);
    }
    if (shown === link) tell();
  }

  // Another origin does not let the page read its answer, but it does say that there was one.
  async function ask(link) {
    if (!link.watch || performance.now() - link.asked < EVERY) return false;
    const start = (link.asked = performance.now());
    if (!link.text) link.text = tr("starting", "arrancando");
    try {
      const own = link.a.origin === location.origin;
      const answer = await fetch(link.a.dataset.ask ?? link.a.href.split("#")[0], { method: "HEAD", mode: own ? "same-origin" : "no-cors", cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(9000) });
      if (own && !answer.ok) throw answer.status;
      link.ms = Math.round(performance.now() - start);
      set(link, "ok", `${link.ms} ms`);
    } catch {
      // Red needs an earlier answer, as in the program. A blocked request alone proves nothing.
      if (link.ms || !navigator.onLine) set(link, "fail", "");
      else set(link, "gray", "");
    }
    return true;
  }

  const tip = end.querySelector(".ts-tip");
  let shown;
  const WORD = { ok: tr("up", "responde"), fail: tr("not responding", "no responde"), gray: tr("no data", "sin datos") };
  function tell() {
    tip.hidden = !shown;
    if (!shown) return;
    const { watch, text, is, name, a } = shown;
    const [title, more] = tip.children;
    title.textContent = watch ? `${name} · ${text === tr("starting", "arrancando") ? text : WORD[is]}` : a.href.slice(7);
    more.textContent = watch && is === "ok" ? text : "";
    const [x] = at(shown);
    const half = tip.offsetWidth / 2;
    const left = Math.min(Math.max(x, half + 12), end.clientWidth - half - 12) - half;
    const spot = shown.canvas.getBoundingClientRect().top - end.getBoundingClientRect().top;
    tip.style.transform = `translate(${left}px, ${spot - 26 - tip.offsetHeight}px)`;
    tip.style.bottom = "auto";
    tip.style.top = "0";
  }
  for (const link of links) {
    const show = () => { shown = link; tell(); if (link.watch) ask(link).then((asked) => { if (!asked && link.since === undefined) wave(link); }); else wave(link); };
    const hide = () => { if (shown === link) { shown = undefined; tell(); } };
    link.a.addEventListener("pointerenter", (event) => { if (event.pointerType === "mouse") show(); });
    link.a.addEventListener("pointerleave", hide);
    link.a.addEventListener("focus", () => { if (link.a.matches(":focus-visible")) show(); });
    link.a.addEventListener("blur", hide);
    paint(link);
  }
  face.onload = () => paint(links.find((link) => link.icon === "me"));
  // The icon of gvaste.dev
  face.src = "data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iMzIiIGhlaWdodD0iMzIiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDE2IDE2IiBzaGFwZS1yZW5kZXJpbmc9ImNyaXNwRWRnZXMiPgogIDxwYXRoIGZpbGw9IiNjODE3M2EiIGQ9Ik0xIDBoMTR2MWgtMTR6TTAgMWgydjFoLTJ6TTMgMWgxMHYxaC0xMHpNMTQgMWgydjFoLTJ6TTAgMmgydjFoLTJ6TTQgMmg4djFoLTh6TTE0IDJoMnYxaC0yek0wIDNoMnYxaC0yek01IDNoNnYxaC02ek0xNCAzaDJ2MWgtMnpNMCA0aDJ2MWgtMnpNNiA0aDR2MWgtNHpNMTQgNGgydjFoLTJ6TTAgNWgydjFoLTJ6TTE0IDVoMnYxaC0yek0wIDZoMXYxaC0xek0xNSA2aDF2MWgtMXpNMCA3aDF2MWgtMXpNMTUgN2gxdjFoLTF6TTAgOGgxdjFoLTF6TTE1IDhoMXYxaC0xek0wIDloMXYxaC0xek0xNSA5aDF2MWgtMXpNMCAxMGgxdjFoLTF6TTE1IDEwaDF2MWgtMXpNMCAxMWgxdjFoLTF6TTE1IDExaDF2MWgtMXpNMCAxMmgydjFoLTJ6TTE0IDEyaDJ2MWgtMnpNMCAxM2gzdjFoLTN6TTEzIDEzaDN2MWgtM3pNMCAxNGgxNnYxaC0xNnpNMSAxNWgxNHYxaC0xNHoiIC8+CiAgPHBhdGggZmlsbD0iIzBjMDcwOCIgZD0iTTIgMWgxdjFoLTF6TTEzIDFoMXYxaC0xek0yIDJoMXYxaC0xek0xMyAyaDF2MWgtMXpNMyA4aDF2MWgtMXpNMTIgOGgxdjFoLTF6TTMgOWgxdjFoLTF6TTEyIDloMXYxaC0xeiIgLz4KICA8cGF0aCBmaWxsPSIjMWMxNDE2IiBkPSJNMyAyaDF2MWgtMXpNMTIgMmgxdjFoLTF6TTIgM2gxdjFoLTF6TTQgM2gxdjFoLTF6TTExIDNoMXYxaC0xek0xMyAzaDF2MWgtMXpNMiA0aDF2MWgtMXpNNSA0aDF2MWgtMXpNMTAgNGgxdjFoLTF6TTEzIDRoMXYxaC0xek0yIDVoMTJ2MWgtMTJ6TTEgNmg2djFoLTZ6TTkgNmg2djFoLTZ6TTEgN2gxdjFoLTF6TTUgN2g2djFoLTZ6TTE0IDdoMXYxaC0xek0xIDhoMXYxaC0xek01IDhoNnYxaC02ek0xNCA4aDF2MWgtMXpNMSA5aDF2MWgtMXpNNSA5aDZ2MWgtNnpNMTQgOWgxdjFoLTF6TTEgMTBoNnYxaC02ek05IDEwaDZ2MWgtNnpNMSAxMWgxNHYxaC0xNHpNMiAxMmgxMnYxaC0xMnpNMyAxM2gxMHYxaC0xMHoiIC8+CiAgPHBhdGggZmlsbD0iIzQzMzYzYSIgZD0iTTcgNmgydjFoLTJ6IiAvPgogIDxwYXRoIGZpbGw9IiNhODNlMjIiIGQ9Ik0zIDNoMXYxaC0xek0xMiAzaDF2MWgtMXpNMyA0aDJ2MWgtMnpNMTEgNGgydjFoLTJ6IiAvPgogIDxwYXRoIGZpbGw9IiNmZmNmNGEiIGQ9Ik0yIDdoM3YxaC0zek0xMSA3aDN2MWgtM3oiIC8+CiAgPHBhdGggZmlsbD0iI2Q4ODYyYSIgZD0iTTIgOGgxdjFoLTF6TTQgOGgxdjFoLTF6TTExIDhoMXYxaC0xek0xMyA4aDF2MWgtMXpNMiA5aDF2MWgtMXpNNCA5aDF2MWgtMXpNMTEgOWgxdjFoLTF6TTEzIDloMXYxaC0xeiIgLz4KICA8cGF0aCBmaWxsPSIjZTg3NDdjIiBkPSJNNyAxMGgydjFoLTJ6IiAvPgo8L3N2Zz4K";

  const time = end.querySelector("time");
  let clock;
  const tick = () => { clearTimeout(clock); time.textContent = new Date().toLocaleTimeString(document.documentElement.lang, { hour: "2-digit", minute: "2-digit" }); if (near) clock = setTimeout(tick, 60500 - (Date.now() % 60000)); };

  // The program keeps asking. Here one site at a time, and only while somebody is looking.
  let turns = 0, round;
  const again = () => { clearTimeout(round); if (near && !document.hidden && !still.matches && turns < 24) round = setTimeout(() => { ask(links[(turns++ * 4) % links.length]); again(); }, 5000); };
  document.addEventListener("visibilitychange", again);

  let seen = false;
  new IntersectionObserver((entries) => { const entry = entries.at(-1);
    near = entry.isIntersecting;
    tick();
    if (near) frame ||= requestAnimationFrame(draw);
    if (seen) again();
    if (seen || entry.intersectionRatio < 0.45) return;
    seen = true;
    links.forEach((link, i) => setTimeout(ask, 200 + i * 230, link));
    again();
  }, { threshold: [0, 0.5] }).observe(end);
  new ResizeObserver(() => { wall.layout(); frame ||= requestAnimationFrame(draw); }).observe(end);
  // When the connection falls, so do the dots.
  addEventListener("offline", () => links.forEach((link, i) => link.watch && setTimeout(set, i * 120, link, "fail", "")));
  addEventListener("online", () => links.forEach((link, i) => { link.asked = -EVERY; setTimeout(ask, 600 + i * 160, link); }));
  end.querySelector(".ts-lang").addEventListener("click", (event) => { try { localStorage.setItem("site.language", event.currentTarget.lang); } catch { /* Follow the link. */ } });
})();
