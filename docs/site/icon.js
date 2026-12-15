// The pixels of the tray icon: a port of src/icon.rs (4x4 samples per pixel, same dot, same rim).
// The neutral icon is the one the program draws. The other three belong to the example projects.
(() => {
  const DOT = { ok: [0xc4, 0xea, 0x2a], warn: [0xf5, 0xa3, 0x2e], fail: [0xff, 0x43, 0x57], gray: [0x8b, 0x8f, 0x94] };
  const g = (v, a = 1) => [v / 255, v / 255, v / 255, a];
  const rgb = (c, a = 1) => [c[0] / 255, c[1] / 255, c[2] / 255, a];

  function over(dst, src) {
    const a = src[3] + dst[3] * (1 - src[3]);
    if (a <= 0) return [0, 0, 0, 0];
    const mix = (i) => (src[i] * src[3] + dst[i] * dst[3] * (1 - src[3])) / a;
    return [mix(0), mix(1), mix(2), a];
  }

  function sample(x, y, shade) {
    const acc = [0, 0, 0, 0];
    for (let j = 0; j < 4; j++)
      for (let i = 0; i < 4; i++) {
        const p = shade(x + (i + 0.5) / 4, y + (j + 0.5) / 4);
        for (let k = 0; k < 3; k++) acc[k] += p[k] * p[3];
        acc[3] += p[3];
      }
    return acc[3] <= 0 ? [0, 0, 0, 0] : [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3], acc[3] / 16];
  }

  const pack = (p) => p.map((v) => Math.floor(Math.min(1, Math.max(0, v)) * 255 + 0.5));

  const inBox = (x, y, l, t, r, b, rad) => {
    const dx = Math.max(l + rad - x, 0, x - (r - rad));
    const dy = Math.max(t + rad - y, 0, y - (b - rad));
    return x >= l && x <= r && y >= t && y <= b && dx * dx + dy * dy <= rad * rad;
  };

  const SHAPES = {
    // draw_base() of the program
    neutral: (s) => (px, py) => {
      const r = Math.hypot(px - s / 2, py - s / 2);
      let p = [0, 0, 0, 0];
      if (r <= s * 0.48) p = rgb([0x20, 0x21, 0x24]);
      if (Math.abs(r - s * 0.465) <= s * 0.025) p = over(p, rgb([0x77, 0x7c, 0x82]));
      if (Math.abs(r - s * 0.32) <= Math.max(s * 0.03, 0.6)) p = over(p, rgb([0xe8, 0xea, 0xed]));
      if (r <= Math.max(s * 0.06, 0.9)) p = over(p, rgb([0xe8, 0xea, 0xed]));
      return p;
    },
    // a sheet with three lines
    notes: (s) => (px, py) => {
      const [x, y] = [px / s, py / s];
      if (!inBox(x, y, 0.125, 0.04, 0.875, 0.96, 0.09)) return [0, 0, 0, 0];
      const line = [0.25, 0.42, 0.59].some((t, i) => y >= t && y <= t + 0.084 && x >= 0.25 && x <= [0.75, 0.75, 0.5][i]);
      return line ? g(0x4a) : g(0xec);
    },
    // a shopping bag
    shop: (s) => (px, py) => {
      const [x, y] = [px / s, py / s];
      const side = 0.17 - y * 0.12;
      if (!inBox(x, y, side, 0.04, 1 - side, 0.96, 0.07)) return [0, 0, 0, 0];
      const handle = y >= 0.25 ? Math.abs(Math.hypot(x - 0.5, y - 0.25) - 0.19) <= 0.042 : y >= 0.17 && Math.abs(Math.abs(x - 0.5) - 0.19) <= 0.042;
      return handle ? g(0x26) : g(0xb4);
    },
    // a sun over two hills
    photos: (s) => (px, py) => {
      const [x, y] = [px / s, py / s];
      if (!inBox(x, y, 0.04, 0.085, 0.96, 0.915, 0.11)) return [0, 0, 0, 0];
      if (Math.hypot(x - 0.68, y - 0.32) <= 0.1) return g(0xf2);
      if (y > 0.36 + Math.abs(x - 0.36) * 0.95) return g(0xc2);
      return g(0x55);
    },
  };

  /** RGBA pixels, top row first, of `shape` with the status dot on top (`dot` may be null). */
  function pixels(shape, size, dot) {
    const s = size;
    const base = SHAPES[shape](s);
    const inner = Math.max(s * 0.2, 3);
    const outer = inner + Math.max(s / 16, 1);
    const c = s - outer;
    const out = new Uint8ClampedArray(s * s * 4);
    for (let y = 0; y < s; y++)
      for (let x = 0; x < s; x++) {
        let px = pack(sample(x, y, base));
        const top = dot
          ? sample(x, y, (a, b) => {
              const r = Math.hypot(a - c, b - c);
              return r <= inner ? rgb(DOT[dot]) : r <= outer ? g(0x10, 0.92) : [0, 0, 0, 0];
            })
          : [0, 0, 0, 0];
        if (top[3] > 0) px = pack(over(px.map((v) => v / 255), top));
        out.set(px, (y * s + x) * 4);
      }
    return out;
  }

  function paint(canvas, shape, size, dot) {
    canvas.width = canvas.height = size;
    canvas.getContext("2d").putImageData(new ImageData(pixels(shape, size, dot), size, size), 0, 0);
  }

  globalThis.trayIcon = { pixels, paint };
})();
