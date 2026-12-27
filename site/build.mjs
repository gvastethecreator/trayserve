// Bundles the React Bits islands of the landing into docs/site/bits.js and docs/site/bits.css.
// React runs as preact/compat: the same components in a fraction of the bytes.
import { build } from "esbuild";

const react = "preact/compat";
await build({
  entryPoints: ["src/main.jsx"],
  outfile: "../docs/site/bits.js",
  bundle: true,
  format: "esm",
  minify: true,
  target: "es2020",
  jsx: "automatic",
  jsxImportSource: "preact",
  alias: {
    react,
    "react-dom": react,
    "react-dom/client": "preact/compat/client",
    "react/jsx-runtime": "preact/jsx-runtime",
    "motion/react": "./src/motion-lite.jsx",
  },
  define: { "process.env.NODE_ENV": '"production"' },
  legalComments: "eof",
  banner: {
    js: "/*! Components from React Bits, (c) 2026 David Haz, MIT + Commons Clause: https://github.com/DavidHDev/react-bits/blob/main/LICENSE.md */",
    css: "/*! Components from React Bits, (c) 2026 David Haz, MIT + Commons Clause: https://github.com/DavidHDev/react-bits/blob/main/LICENSE.md */",
  },
  logLevel: "info",
});

await import("./pages.mjs");
