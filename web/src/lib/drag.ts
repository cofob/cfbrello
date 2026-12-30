import { tick } from "svelte";
import { ms } from "./motion.svelte";

/** Pixels that a mouse moves before a press is a drag. */
const MOUSE_SLOP = 5;
/** A finger must rest for this time, because a quick move scrolls. */
const LONG_PRESS = 280;
const TOUCH_SLOP = 10;
/** Width of the area at the edge of a scroller that scrolls it. */
const EDGE = 56;

export interface DragHandler {
  /** Returns the element to drag, or null if the press is for something else. */
  pick(target: Element): HTMLElement | null;
  start(element: HTMLElement): void;
  /** Runs for each move, with the element below the pointer. */
  over(x: number, y: number, below: Element | null): void;
  /** Applies or cancels the drag. Returns the element where the picture of the dragged one lands. */
  end(commit: boolean): HTMLElement | null | Promise<HTMLElement | null>;
  /** Runs after the picture landed. */
  settled(): void;
}

/**
 * Dragging with a mouse, a pen, or a finger. The native drag and drop of browsers does not scroll well on phones and
 * has no animations.
 */
export const draggable = (handler: DragHandler) => (root: HTMLElement) => {
  root.addEventListener("pointerdown", press);
  root.addEventListener("contextmenu", stopMenu);
  // The browser decides at the start of a touch whether a page can stop its scrolling, so this is always here.
  root.addEventListener("touchmove", stopScroll, { passive: false });
  let touching = false;
  let lifted = false;

  function stopScroll(event: Event) {
    if (lifted && event.cancelable) event.preventDefault();
  }

  /** A long press must not open the menu of a link. */
  function stopMenu(event: Event) {
    if (touching) event.preventDefault();
  }

  function press(down: PointerEvent) {
    const target = down.target as Element;
    // On a Mac, a click with Control opens the menu.
    if (down.button !== 0 || down.ctrlKey || !down.isPrimary) return;
    const element = handler.pick(target);
    if (!element) return;
    const touch = down.pointerType === "touch";
    const events = new AbortController();
    const { signal } = events;
    let ghost: HTMLElement | null = null;
    let [x, y] = [down.clientX, down.clientY];
    let frame = 0;
    touching = touch;

    const timer = touch ? setTimeout(lift, LONG_PRESS) : 0;
    addEventListener("pointermove", move, { signal });
    addEventListener("pointerup", () => void drop(true), { signal });
    addEventListener("pointercancel", () => void drop(false), { signal });
    addEventListener("keydown", (event) => event.key === "Escape" && ghost && (event.preventDefault(), void drop(false)), {
      signal,
      capture: true,
    });
    // The finger's events stay with their first element, even if the page removes it during the drag.
    target.addEventListener("touchmove", stopScroll, { signal, passive: false });

    function move(event: PointerEvent) {
      if (event.pointerId !== down.pointerId) return;
      [x, y] = [event.clientX, event.clientY];
      const distance = Math.hypot(x - down.clientX, y - down.clientY);
      if (ghost) paint();
      else if (touch && distance > TOUCH_SLOP) void drop(false);
      else if (!touch && distance > MOUSE_SLOP) lift();
    }

    function lift() {
      const box = element!.getBoundingClientRect();
      ghost = element!.cloneNode(true) as HTMLElement;
      ghost.classList.add("ghost");
      ghost.inert = true;
      ghost.style.cssText += `inline-size:${box.width}px;block-size:${box.height}px;left:${box.left}px;top:${box.top}px`;
      // The colors come from custom properties of the parents.
      element!.closest<HTMLElement>("[data-ghosts]")!.append(ghost);
      ghost.animate({ rotate: ["0deg", "2.5deg"], scale: [1, 1.03] }, { duration: ms(160), easing: "ease-out", fill: "forwards" });
      document.documentElement.dataset.dragging = "";
      lifted = true;
      getSelection()?.empty();
      if (touch) navigator.vibrate?.(12);
      handler.start(element!);
      paint();
      frame = requestAnimationFrame(scroll);
    }

    function paint() {
      ghost!.style.translate = `${x - down.clientX}px ${y - down.clientY}px`;
      handler.over(x, y, document.elementFromPoint(x, y));
    }

    /** Scrolls the areas below the pointer while it is near their edges. */
    function scroll() {
      const speed = (start: number, end: number, at: number) => {
        if (at < start + EDGE) return -Math.min(1, (start + EDGE - at) / EDGE) * 9;
        if (at > end - EDGE) return Math.min(1, (at - end + EDGE) / EDGE) * 9;
        return 0;
      };
      const below = document.elementFromPoint(x, y);
      const column = below?.closest("[data-scroll=y]");
      const row = below?.closest("[data-scroll=x]");
      if (column) {
        const box = column.getBoundingClientRect();
        column.scrollTop += speed(box.top, box.bottom, y);
      }
      if (row) {
        const box = row.getBoundingClientRect();
        row.scrollLeft += speed(box.left, box.right, x);
      }
      if (column || row) handler.over(x, y, below);
      frame = requestAnimationFrame(scroll);
    }

    async function drop(commit: boolean) {
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      events.abort();
      setTimeout(() => (touching = false));
      lifted = false;
      if (!ghost) return;
      const picture = ghost;
      // The click after a drag must not open the card.
      const stopClick = (event: Event) => (event.preventDefault(), event.stopPropagation());
      addEventListener("click", stopClick, { capture: true, once: true });
      setTimeout(() => removeEventListener("click", stopClick, { capture: true }), 50);
      delete document.documentElement.dataset.dragging;

      const place = await handler.end(commit);
      await tick();
      if (place?.isConnected) {
        const [from, to] = [picture.getBoundingClientRect(), place.getBoundingClientRect()];
        const [dx, dy] = [to.left + to.width / 2 - from.left - from.width / 2, to.top + to.height / 2 - from.top - from.height / 2];
        const end = `${x - down.clientX + dx}px ${y - down.clientY + dy}px`;
        const landing = picture.animate(
          { translate: [picture.style.translate, end], rotate: ["2.5deg", "0deg"], scale: [1.03, 1] },
          { duration: ms(220), easing: "cubic-bezier(0.2, 0.8, 0.2, 1)", fill: "forwards" },
        );
        await landing.finished.catch(() => {});
      }
      picture.remove();
      handler.settled();
    }
  }

  return () => {
    root.removeEventListener("pointerdown", press);
    root.removeEventListener("contextmenu", stopMenu);
    root.removeEventListener("touchmove", stopScroll);
  };
};

/** The first element whose center is after the pointer. Running animations do not change the result. */
export function firstAfter(container: HTMLElement, items: HTMLElement[], at: number, axis: "x" | "y"): HTMLElement | undefined {
  const box = container.getBoundingClientRect();
  const origin = axis === "x" ? box.left - container.scrollLeft : box.top - container.scrollTop;
  return items.find((item) => {
    const [start, size] = axis === "x" ? [item.offsetLeft, item.offsetWidth] : [item.offsetTop, item.offsetHeight];
    return at < origin + start + size / 2;
  });
}
