import { tick } from "svelte";
import { cubicOut } from "svelte/easing";
import { MediaQuery } from "svelte/reactivity";
import { crossfade, scale } from "svelte/transition";

const reduced = new MediaQuery("(prefers-reduced-motion: reduce)");
const root = document.documentElement;
/** While a view transition changes the page, it alone animates. */
let changing = false;

/** The duration of an animation, or 0 for people who do not want them. */
export const ms = (duration: number) => (reduced.current || changing || "still" in root.dataset ? 0 : duration);

interface TransitionOptions {
  /** Lets the stylesheet choose another animation, with `:root[data-transition]`. */
  kind?: string;
  /** The side that the new content comes from: -1 is the left one. */
  direction?: -1 | 0 | 1;
  /** An old element that becomes the new element with this view transition name, or the other way round. */
  morph?: { name: string; from?: Element | null; to?: () => Element | null };
}

let current: ViewTransition | undefined;

/** Changes the state with a view transition, where the browser has them. */
export async function transition(update: () => void, { kind = "fade", direction = 0, morph }: TransitionOptions = {}) {
  if (!document.startViewTransition || !ms(1) || document.hidden || "dragging" in root.dataset) {
    update();
    return tick();
  }
  const setName = (element: Element | null | undefined, name: string) => {
    if (element instanceof HTMLElement) element.style.viewTransitionName = name;
  };
  root.dataset.transition = kind;
  root.style.setProperty("--shift", String(direction));
  if (morph) setName(morph.from, morph.name);
  let target: Element | null | undefined;
  const view = document.startViewTransition(async () => {
    changing = true;
    try {
      setName(morph?.from, "");
      update();
      await tick();
      target = morph?.to?.();
      if (morph) setName(target, morph.name);
      root.toggleAttribute("data-morph", Boolean(target ?? morph?.from));
    } finally {
      changing = false;
    }
  });
  current = view;
  // A newer transition or a hidden window stops the animation. The state changes anyway.
  view.ready.catch(() => {});
  await view.updateCallbackDone;
  await view.finished;
  setName(target, "");
  if (current !== view) return;
  delete root.dataset.transition;
  delete root.dataset.morph;
}

/** Moves the neighbors of a changed item to their new places. Unlike `flip` of Svelte, it does not stretch them. */
export function shift(_node: Element, { from, to }: { from: DOMRect; to: DOMRect }, { still = false } = {}) {
  const [dx, dy] = [from.left - to.left, from.top - to.top];
  return {
    duration: still || (dx === 0 && dy === 0) ? 0 : ms(220),
    easing: cubicOut,
    css: (_t: number, u: number) => `translate: ${u * dx}px ${u * dy}px`,
  };
}

/** Flies a card from one list to another one. New and archived cards grow and shrink. */
export const [send, receive] = crossfade({
  duration: (distance) => ms(Math.min(180 + distance / 4, 420)),
  easing: cubicOut,
  fallback: (node) => scale(node, { duration: ms(200), start: 0.92 }),
});
