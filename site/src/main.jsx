// The animated parts of the landing. The page is plain HTML and reads fine without them: each
// element with data-island already holds its text, and this replaces it with the live version.
import { createRoot } from "react-dom/client";
import { useEffect, useRef } from "react";
import BorderGlow from "./bits/BorderGlow.jsx";
import ClickSpark from "./bits/ClickSpark.jsx";
import CountUp from "./bits/CountUp.jsx";
import LogoLoop from "./bits/LogoLoop.jsx";
import ShinyText from "./bits/ShinyText.jsx";
import StarBorder from "./bits/StarBorder.jsx";
import {
  siAstro, siBun, siDeno, siDjango, siDotnet, siExpress, siFastapi, siFastify, siFlask, siGo, siHugo, siJupyter,
  siLaravel, siNestjs, siNextdotjs, siNuxt, siOllama, siPhoenixframework, siRemix, siRubyonrails, siSpringboot,
  siStorybook, siStreamlit, siSvelte, siVite,
} from "simple-icons";

const OK = "#c4ea2a";
const DOTS = ["#c4ea2a", "#c4ea2a", "#c4ea2a", "#f5a32e", "#ff4357", "#8b8f94"];

// Logos from Simple Icons (CC0), keyed by the names in the page. Shown in one gray, as the page is.
const LOGOS = {
  Vite: siVite, "Next.js": siNextdotjs, Astro: siAstro, Nuxt: siNuxt, SvelteKit: siSvelte, Remix: siRemix,
  Express: siExpress, Fastify: siFastify, NestJS: siNestjs, Rails: siRubyonrails, Django: siDjango, FastAPI: siFastapi,
  Flask: siFlask, Laravel: siLaravel, Phoenix: siPhoenixframework, "Spring Boot": siSpringboot, "ASP.NET": siDotnet,
  Go: siGo, Bun: siBun, Deno: siDeno, Hugo: siHugo, Storybook: siStorybook, Jupyter: siJupyter, Streamlit: siStreamlit,
  Ollama: siOllama,
};

/** Puts back the nodes that were in the page before the island took the element. */
function Adopt({ nodes }) {
  const ref = useRef(null);
  useEffect(() => ref.current?.append(...nodes), [nodes]);
  return <span ref={ref} style={{ display: "contents" }} />;
}

const take = (el) => {
  const nodes = [...el.childNodes];
  el.replaceChildren();
  return nodes;
};

const islands = {
  shiny: (el) => (
    <ShinyText text={el.textContent} color="#a3a3a3" shineColor="#f2f2f2" speed={3.2} delay={2.4} shineWidth={30} />
  ),

  count: (el) => {
    const d = el.dataset;
    return (
      <CountUp to={+d.to} from={+(d.from ?? 0)} duration={1.6} decimals={+(d.decimals ?? 0)} suffix={d.suffix ?? ""} />
    );
  },

  star: (el) => {
    const nodes = take(el);
    return (
      <StarBorder as="div" color={OK} duration={5} radius={6} thickness={1} glow={0.5} hover="lap" clickPulse={false} backgroundColor="#191919" borderColor="#333" style={{ padding: 0 }}>
        <Adopt nodes={nodes} />
      </StarBorder>
    );
  },

  glow: (el) => {
    const nodes = take(el);
    const c = el.dataset.color ?? OK;
    return (
      <BorderGlow backgroundColor="#161616" borderRadius={9} glowRadius={15} glowColor={el.dataset.hsl ?? "72 82 54"} colors={[c, "#3a3a3a", "#f2f2f2"]} fillOpacity={0.18} edgeSensitivity={26} coneSpread={22}>
        <Adopt nodes={nodes} />
      </BorderGlow>
    );
  },

  stacks: (el) => {
    const names = el.textContent.split(",").map((s) => s.trim()).filter(Boolean);
    const logos = names.map((name, i) => ({
      title: name,
      node: (
        <span className="stack">
          {LOGOS[name] && (
            <span className="logo">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d={LOGOS[name].path} /></svg>
              <i style={{ background: DOTS[(i * 7) % DOTS.length] }} />
            </span>
          )}
          {name}
        </span>
      ),
    }));
    return <LogoLoop logos={logos} intro={false} speed={34} gap={44} logoHeight={22} fadeOut pauseOnHover scaleOnHover={false} draggable={false} ariaLabel={document.documentElement.lang === "es" ? "Servidores compatibles" : "Servers it works with"} />;
  },
};

for (const el of document.querySelectorAll("[data-island]")) {
  const make = islands[el.dataset.island];
  if (make) createRoot(el).render(make(el));
}

// Sparks on every copy and install button, from one layer over the page.
const sparks = { current: null };
const layer = document.createElement("div");
layer.className = "sparks";
document.body.append(layer);
createRoot(layer).render(
  <ClickSpark ref={sparks} sparkColor={OK} sparkCount={10} sparkRadius={26} sparkSize={9} duration={460} style={{ position: "fixed", inset: 0, pointerEvents: "none", zIndex: 50 }} />,
);
document.addEventListener("click", (e) => {
  const b = e.target.closest?.("[data-copy], [data-spark]");
  if (!b) return;
  const r = b.getBoundingClientRect();
  const x = e.detail ? e.clientX : r.left + r.width / 2;
  const y = e.detail ? e.clientY : r.top + r.height / 2;
  sparks.current?.spark(x, y);
});

// Blocks slide in once, as they reach the screen: site.css hides them until then.
const seen = new IntersectionObserver(
  (entries) => {
    for (const e of entries) {
      if (e.isIntersecting) {
        e.target.classList.add("in");
        seen.unobserve(e.target);
      }
    }
  },
  { rootMargin: "0px 0px -8% 0px" },
);
for (const el of document.querySelectorAll(".rise")) seen.observe(el);
document.documentElement.classList.add("reveal");
