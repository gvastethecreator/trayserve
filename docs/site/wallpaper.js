// The wallpaper of both desktops: rings around the tray, like the ones of the neutral icon, drawn in
// cells as big as the pixels of the icons. Every fourth ring belongs to one server and it is there only
// while that server answers. When a server changes, a wave leaves its icon and its rings change as it
// passes. At rest nothing is drawn.
(() => {
  const BACK = 0x11;
  const COLOR = { ok: [0xc4, 0xea, 0x2a], warn: [0xf5, 0xa3, 0x2e], fail: [0xff, 0x43, 0x57], gray: [0x8b, 0x8f, 0x94] };
  const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => (v + 0.5) / 16);
  const STEP = 11; // cells from one ring to the next
  const TAIL = 34; // cells behind the front that still glow
  const LEVELS = 4;
  const TEXT_MAX = 0.034; // luminance that keeps the dimmest text of the page above 4.5:1
  const WAVE = 1.9; // seconds

  const luminance = (c) =>
    c.reduce((sum, v, i) => sum + [0.2126, 0.7152, 0.0722][i] * ((v / 255 + 0.055) / 1.055) ** 2.4, 0);
  const pack = ([r, g, b]) => ((255 << 24) | (b << 16) | (g << 8) | r) >>> 0;
  const GRAYS = [BACK, 0x18, 0x1f, 0x28, 0x33].map((v) => pack([v, v, v]));
  const TINTS = {};
  for (const [name, c] of Object.entries(COLOR)) {
    const steps = [0, 0.13, 0.27, 0.45, 0.7].map((a) => c.map((v) => Math.round(BACK + (v - BACK) * a * (name === "gray" ? 0.5 : 1))));
    TINTS[name] = { steps: steps.map(pack), safe: steps.findLastIndex((s) => luminance(s) < TEXT_MAX) };
  }

  /** How much of its rings a server keeps. */
  const strength = (phase) => {
    if (phase.is !== "up") return 0;
    return ["fail", "unknown"].includes(phase.report.level) ? 0.45 : 1;
  };

  /**
   * @param canvas lies behind a desktop: one of its pixels is one cell
   * @param place () => { width, height, cell, center: [x, y], quiet, big }, in CSS px. The rings avoid
   *   the elements of `quiet`, and a wave is dim both there and behind those of `big`.
   */
  function wallpaper(canvas, place) {
    const ctx = canvas.getContext("2d", { alpha: false });
    let [w, h, size, rise, far] = [0, 0, 1, 0, 0];
    let image;
    let pixels;
    let ring; // brightness of the ring at each cell, already faded by distance and text
    let owner; // the server it belongs to
    let light; // how bright a wave gets there
    let calm; // 1 where there is text

    function layout() {
      const { width, height, cell, center, quiet, big = [] } = place();
      // A resize callback can run during navigation, after the desktop loses its box.
      if (!width || !height) return;
      size = cell;
      w = canvas.width = Math.ceil(width / cell);
      h = canvas.height = Math.ceil(height / cell);
      // The grid hangs from the taskbar, so the cells meet its edge.
      rise = h * cell - height;
      Object.assign(canvas.style, { width: `${w * cell}px`, height: `${h * cell}px`, top: `${-rise}px` });
      image = ctx.createImageData(w, h);
      pixels = new Uint32Array(image.data.buffer);
      ring = new Float32Array(w * h);
      light = new Float32Array(w * h);
      owner = new Uint8Array(w * h);
      calm = new Uint8Array(w * h);
      const [cx, cy] = [center[0] / cell, (center[1] + rise) / cell];
      far = Math.min(Math.hypot(Math.max(cx, w - cx), cy), 230);
      const box = canvas.getBoundingClientRect();
      const boxes = [...quiet, ...big].map((q, i) => {
        const r = q.getBoundingClientRect();
        return [...[r.left - box.left, r.top - box.top, r.right - box.left, r.bottom - box.top].map((v) => v / cell), i < quiet.length];
      });
      for (let y = 0, i = 0; y < h; y++)
        for (let x = 0; x < w; x++, i++) {
          const d = Math.hypot(x + 0.5 - cx, y + 0.5 - cy);
          let text = 0;
          let near = 99;
          for (const [l, t, r, b, clear] of boxes) {
            const gap = Math.hypot(Math.max(l - x, 0, x - r), Math.max(t - y, 0, y - b));
            near = Math.min(near, gap);
            if (clear) text = Math.max(text, 1 - gap / 10);
          }
          const reach = Math.exp(-d / (far * 0.5));
          const line = 0.5 - 0.5 * Math.cos((d * 2 * Math.PI) / STEP);
          ring[i] = line * line * reach * (1 - text) * Math.min(1, (y + 1) / 12) * 4.4;
          owner[i] = Math.floor(d / STEP) & 3;
          light[i] = (0.4 + line * 0.75) * (0.4 + reach) * 5;
          calm[i] = near < 4 ? 1 : 0;
        }
    }

    /**
     * `servers`: four of { before, after, tint, age, at }. Strength before and after the change, color
     * of the wave, seconds since it left and from where, in CSS px. Without `age` there is no wave.
     */
    function draw(servers) {
      if (!image) return;
      const list = servers.map(({ before, after, tint, age = WAVE, at = [0, 0] }) => {
        const p = Math.min(age / WAVE, 1);
        return {
          before,
          after,
          tint: TINTS[tint],
          x: at[0] / size,
          y: (at[1] + rise) / size,
          front: p < 1 ? (1 - (1 - p) ** 2.2) * far * 1.1 : Infinity,
          power: (1 - p) ** 1.3 * Math.min(age / 0.12, 1),
        };
      });
      const waves = list.filter((s) => s.front < Infinity);
      const now = list.map((s) => s.after);
      for (let y = 0, i = 0; y < h; y++) {
        const row = (y & 3) * 4;
        for (let x = 0; x < w; x++, i++) {
          const b = BAYER[row + (x & 3)];
          const mine = list[owner[i]];
          let part = now[owner[i]];
          let hit = 0;
          let tint;
          for (const s of waves) {
            const dx = x + 0.5 - s.x;
            const dy = y + 0.5 - s.y;
            const gap = s.front - Math.sqrt(dx * dx + dy * dy);
            if (gap <= 0) {
              if (s === mine) part = s.before;
            } else if (gap < TAIL) {
              const fade = 1 - gap / TAIL;
              const a = s.power * fade * fade * fade * Math.min(gap / 1.5, 1);
              if (a > hit) {
                hit = a;
                tint = s.tint;
              }
            }
          }
          let c = GRAYS[Math.min(LEVELS, (ring[i] * part + b) | 0)];
          if (tint) {
            const level = Math.min(calm[i] ? tint.safe : LEVELS, (hit * light[i] + b) | 0);
            if (level) c = tint.steps[level];
          }
          pixels[i] = c;
        }
      }
      ctx.putImageData(image, 0, 0);
    }

    return { layout, draw };
  }

  globalThis.trayWallpaper = Object.assign(wallpaper, { WAVE, strength });
})();
