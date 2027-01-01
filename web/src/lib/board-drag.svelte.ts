import { can } from "./access.svelte";
import type { DragHandler } from "./drag";
import { firstAfter } from "./drag";
import { placeBefore, placeCard, store } from "./store.svelte";
import type { ListWithCards } from "./types";

type Drag =
  | { kind: "card"; id: number; listId: number; before: number | null }
  | { kind: "list"; id: number; before: number | null };

const state = $state<{ drag: Drag | null; landing: string | null }>({ drag: null, landing: null });
let release: (() => void) | undefined;
let moved = false;

const key = (kind: string, id: number) => `${kind}-${id}`;
const find = (kind: string, id: number) => document.querySelector<HTMLElement>(`[data-item="${key(kind, id)}"]:not(.ghost)`);

/** Whether a card or a list is in the air. Its place on the board is then an empty frame. */
export const isDragged = (kind: "card" | "list", id: number) =>
  state.landing === key(kind, id) || (state.drag !== null && state.drag.kind === kind && state.drag.id === id);

/** Shows the lists as they are after a drop at the current place. */
export function preview(lists: ListWithCards[]): ListWithCards[] {
  const { drag } = state;
  if (drag?.kind === "card") return placeCard(lists, drag.id, drag.listId, drag.before);
  if (drag?.kind === "list") return placeBefore(lists, drag.id, drag.before);
  return lists;
}

/** Viewers do not move cards. */
function isEditable(listId: number): boolean {
  const list = store.lists.find(({ id }) => id === listId);
  return list !== undefined && can(list.board_id, "editor");
}

export const boardDrag: DragHandler = {
  pick(target) {
    if (target.closest("button, input, textarea, select, [contenteditable], .cf-menu")) return null;
    const card = target.closest<HTMLElement>("[data-item^=card]");
    if (card && !isEditable(Number(card.closest<HTMLElement>("[data-list]")?.dataset.list))) return null;
    return card ?? target.closest("[data-handle]")?.closest<HTMLElement>("[data-item^=list]") ?? null;
  },
  start(element) {
    const [kind, id] = element.dataset.item!.split("-") as ["card" | "list", string];
    release = store.hold();
    moved = false;
    if (kind === "card") {
      const list = store.lists.find((list) => list.cards.some((card) => card.id === +id));
      const index = list?.cards.findIndex((card) => card.id === +id) ?? 0;
      state.drag = { kind, id: +id, listId: list?.id ?? 0, before: list?.cards[index + 1]?.id ?? null };
    } else {
      const lists = store.board?.lists ?? [];
      state.drag = { kind, id: +id, before: lists[lists.findIndex((list) => list.id === +id) + 1]?.id ?? null };
    }
  },
  over(x, y, below) {
    const { drag } = state;
    if (!drag) return;
    const idOf = (element: HTMLElement | undefined) => (element ? Number(element.dataset.item!.split("-")[1]) : null);
    if (drag.kind === "list") {
      const row = below?.closest<HTMLElement>("[data-scroll=x]");
      if (!row) return;
      const others = [...row.querySelectorAll<HTMLElement>("[data-item^=list]")].filter((list) => idOf(list) !== drag.id);
      const before = idOf(firstAfter(row, others, x, "x"));
      if (before !== drag.before) {
        moved = true;
        drag.before = before;
      }
      return;
    }
    const column = below?.closest<HTMLElement>("[data-list]");
    const cards = column?.querySelector<HTMLElement>("[data-scroll=y]");
    if (!column || !cards) return;
    const others = [...cards.querySelectorAll<HTMLElement>("[data-item^=card]")].filter((card) => idOf(card) !== drag.id);
    const before = idOf(firstAfter(cards, others, y, "y"));
    const listId = Number(column.dataset.list);
    if (!isEditable(listId)) return;
    if (listId !== drag.listId || before !== drag.before) {
      moved = true;
      state.drag = { ...drag, listId, before };
    }
  },
  end(commit) {
    const { drag } = state;
    if (!drag) return null;
    if (commit && moved) {
      if (drag.kind === "card") void store.moveCard(drag.id, drag.listId, drag.before);
      else void store.moveList(drag.id, drag.before);
    }
    state.landing = key(drag.kind, drag.id);
    state.drag = null;
    release?.();
    return Promise.resolve().then(() => find(drag.kind, drag.id));
  },
  settled() {
    state.landing = null;
  },
};
