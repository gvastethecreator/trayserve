// How an answer becomes a dot and a tooltip: a port of src/status.rs, English texts included.
(() => {
  const tr = (en, es) => globalThis.document?.documentElement.lang === "es" ? es : en;
  const BODY_MAX = 4096;
  const LINE_MAX = 60;
  const TIP_MAX = 127;

  // The program's own small JSON reader: lenient with bare words, strict with structure.
  // Returns undefined where the Rust version returns None.
  function parse(text) {
    const s = [...text].slice(0, BODY_MAX);
    const space = (c) => c === " " || c === "\n" || c === "\t" || c === "\r" || c === "\f";
    let i = 0;
    let depth = 0;
    const ws = () => {
      while (space(s[i])) i++;
    };
    const eat = (c) => {
      ws();
      if (s[i] !== c) return false;
      i++;
      return true;
    };
    function hex() {
      const digits = s.slice(i, i + 4).join("");
      if (!/^[0-9a-f]{4}$/i.test(digits)) return undefined;
      i += 4;
      return parseInt(digits, 16);
    }
    function string() {
      if (s[i] !== '"') return undefined;
      i++;
      let out = "";
      while (i < s.length) {
        const c = s[i++];
        if (c === '"') return out;
        if (c !== "\\") {
          out += c;
          continue;
        }
        const e = s[i++];
        if (e === undefined) return undefined;
        if (e === "n" || e === "t" || e === "r") out += " ";
        else if (e === "u") {
          let code = hex();
          if (code === undefined) return undefined;
          // An emoji comes as two escapes: \ud83d\ude80.
          if (code >= 0xd800 && code < 0xdc00 && s[i] === "\\" && s[i + 1] === "u") {
            const high = i;
            i += 2;
            const low = hex();
            if (low === undefined) return undefined;
            if (low >= 0xdc00 && low < 0xe000) code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
            else i = high;
          }
          out += code >= 0xd800 && code < 0xe000 ? "�" : String.fromCodePoint(code);
        } else out += e;
      }
      return undefined;
    }
    function value() {
      ws();
      depth++;
      const v = depth > 16 ? undefined : inner();
      depth--;
      return v;
    }
    function inner() {
      if (i >= s.length) return undefined;
      if (s[i] === '"') return string();
      if (s[i] === "[") {
        i++;
        const a = [];
        if (eat("]")) return a;
        for (;;) {
          const v = value();
          if (v === undefined) return undefined;
          a.push(v);
          if (eat("]")) return a;
          if (!eat(",")) return undefined;
        }
      }
      if (s[i] === "{") {
        i++;
        const o = { fields: [] };
        if (eat("}")) return o;
        for (;;) {
          ws();
          const k = string();
          if (k === undefined || !eat(":")) return undefined;
          const v = value();
          if (v === undefined) return undefined;
          o.fields.push([k, v]);
          if (eat("}")) return o;
          if (!eat(",")) return undefined;
        }
      }
      const start = i;
      while (i < s.length && !",]}".includes(s[i]) && !space(s[i])) i++;
      return i > start ? null : undefined;
    }
    return value();
  }

  function clip(text, max) {
    const c = [...text.trim()];
    return c.length <= max ? c.join("") : `${c.slice(0, max - 1).join("")}…`;
  }

  /** `level` is undefined without a status, "unknown" for a value the program does not know. */
  function report(body) {
    const out = { json: false, level: undefined, text: undefined, lines: [], clipped: false };
    const v = parse(body.replace(/^\uFEFF/, ""));
    if (!v?.fields) return out;
    out.json = true;
    const line = (t) => {
      const c = clip(t, LINE_MAX);
      if (c !== t.trim()) out.clipped = true;
      return c;
    };
    for (const [k, f] of v.fields) {
      if (k === "status") {
        out.level = ["ok", "warn", "fail"].includes(f) ? f : "unknown";
        out.raw = typeof f === "string" ? f : tr("a non-text value", "un valor que no es texto");
      } else if (k === "text" && typeof f === "string") out.text = line(f);
      else if (k === "lines" && Array.isArray(f)) out.lines = f.filter((x) => typeof x === "string").map(line).slice(0, 2);
    }
    return out;
  }

  // A phase is { is: "unknown" | "starting" | "stopped" | "down" | "up", red?, detail?, report? }
  function dot(p) {
    if (p.is === "up") return { warn: "warn", fail: "fail", unknown: "gray" }[p.report.level] ?? "ok";
    return p.is === "down" && p.red ? "fail" : "gray";
  }

  function word(p) {
    if (p.is === "up") return { ok: "ok", warn: tr("warning", "alerta"), fail: tr("failing", "con error"), unknown: tr("no data", "sin datos") }[p.report.level] ?? tr("responding", "activo");
    return { unknown: tr("no data", "sin datos"), starting: tr("starting…", "iniciando…"), stopped: tr("stopped", "detenido"), down: tr("not responding", "sin respuesta") }[p.is];
  }

  function tooltip(name, p) {
    let lines = [`${name} · ${word(p)}`];
    if (p.is === "up") lines.push(...(p.report.text === undefined ? [] : [p.report.text]), ...p.report.lines);
    else if (p.is === "down" && p.detail) lines.push(clip(p.detail, LINE_MAX));
    const dropped = lines.length > 3;
    const full = lines.slice(0, 3).join("\n");
    if (full.length <= TIP_MAX) return { text: full, cut: false, dropped };
    let out = "";
    for (const c of full) {
      if (out.length + c.length > TIP_MAX - 1) break;
      out += c;
    }
    return { text: `${out}…`, cut: true, dropped };
  }

  globalThis.trayStatus = { report, dot, word, tooltip, TIP_MAX };
})();
