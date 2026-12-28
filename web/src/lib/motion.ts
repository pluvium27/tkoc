import { cubicOut } from "svelte/easing";
import { slide, type TransitionConfig } from "svelte/transition";

/**
 * Motion helpers. Everything is short and eased out. CSS animations and
 * transitions are switched off by the global `prefers-reduced-motion` rule
 * at the end of app.css; Svelte transitions run as Web Animations, so they
 * ask here instead.
 */

/** True when the system asks for reduced motion; read when a transition starts. */
export function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

/**
 * Fold of a tokenizer group's model list: height and opacity, 200 ms, no
 * bounce. `animate: false` (the list's first appearance) and reduced motion
 * both give a duration of 0, i.e. the list is simply there or gone.
 */
export function fold(node: Element, params: { animate: boolean }): TransitionConfig {
  const duration = params.animate && !prefersReducedMotion() ? 200 : 0;
  return slide(node, { duration, easing: cubicOut });
}
