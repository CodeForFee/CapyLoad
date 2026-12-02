import { cubicOut } from 'svelte/easing';

const still = matchMedia('(prefers-reduced-motion: reduce)');
/** Duration that respects the system setting. */
export const ms = (n) => (still.matches ? 0 : n);

/** A row opens its own space, so its neighbours glide instead of jumping. */
export function unfold(node, { duration = 260 } = {}) {
  const h = node.offsetHeight;
  return {
    duration: ms(duration),
    easing: cubicOut,
    css: (t, u) => `height:${t * h}px;opacity:${t};transform:scale(${1 - u * 0.03});overflow:hidden`,
  };
}

export function pop(node, { duration = 170, y = 8 } = {}) {
  return { duration: ms(duration), easing: cubicOut, css: (t, u) => `opacity:${t};transform:translateY(${u * y}px) scale(${1 - u * 0.03})` };
}

/** Glide in from the right while the list makes room; moves the box instead of clipping it. */
export function dockIn(node) {
  const w = node.offsetWidth;
  return { duration: ms(320), easing: cubicOut, css: (t, u) => `margin-right:${-w * u}px;opacity:${t}` };
}
