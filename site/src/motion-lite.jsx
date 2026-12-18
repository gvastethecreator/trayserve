// The four parts of `motion/react` that CountUp and DecryptedText use, without its 170 KB.
// The build points `motion/react` here.
import { forwardRef, useEffect, useState } from "react";

/** CSS cubic-bezier timing: the y for a given x, solved by bisection. */
export function cubicBezier(x1, y1, x2, y2) {
  const at = (a, b, t) => 3 * a * t * (1 - t) ** 2 + 3 * b * t * t * (1 - t) + t ** 3;
  return (x) => {
    if (x <= 0 || x >= 1) return x <= 0 ? 0 : 1;
    let lo = 0;
    let hi = 1;
    let t = x;
    for (let i = 0; i < 24; i++) {
      t = (lo + hi) / 2;
      if (at(x1, x2, t) < x) lo = t;
      else hi = t;
    }
    return at(y1, y2, t);
  };
}

/** A linear tween from `from` to `to`; durations in seconds, like motion's. */
export function animate(from, to, { duration = 0.3, delay = 0, onUpdate, onComplete } = {}) {
  let frame = 0;
  let start = 0;
  const tick = (now) => {
    start ||= now;
    const t = Math.min(1, (now - start) / (duration * 1000) || 1);
    onUpdate?.(from + (to - from) * t);
    if (t < 1) frame = requestAnimationFrame(tick);
    else onComplete?.();
  };
  const timer = setTimeout(() => (frame = requestAnimationFrame(tick)), delay * 1000);
  return {
    stop: () => {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
    },
  };
}

export function useInView(ref, { once = false, margin = "0px", amount = 0 } = {}) {
  const [inView, setInView] = useState(false);
  useEffect(() => {
    const node = ref.current;
    if (!node) return undefined;
    const io = new IntersectionObserver(
      ([e]) => {
        setInView(e.isIntersecting);
        if (e.isIntersecting && once) io.disconnect();
      },
      { rootMargin: margin, threshold: amount },
    );
    io.observe(node);
    return () => io.disconnect();
  }, [ref, once, margin, amount]);
  return inView;
}

/** `motion.span` and friends as plain elements: the components here pass them no motion props. */
const tags = {};
export const motion = new Proxy(tags, {
  // One component per tag: a new one at each render would rebuild the element.
  get: (_, Tag) => (tags[Tag] ??= forwardRef((props, ref) => <Tag ref={ref} {...props} />)),
});
