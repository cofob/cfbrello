import { transition } from "./motion.svelte";

export const boardOf = (path: string) => Number(/^\/b\/(\d+)$/.exec(path)?.[1]) || null;
export const teamOf = (path: string) => Number(/^\/team\/(\d+)$/.exec(path)?.[1]) || null;
export const cardOf = (query: string) => Number(new URLSearchParams(query).get("card")) || null;

/** The address of the page. The open card is in the query, so each page can show it. */
export const route = $state({ path: location.pathname, query: location.search });

const params = $derived(new URLSearchParams(route.query));
export const cardId = () => cardOf(route.query);
export const query = () => params;

/** Loads what the next page needs. The result puts it into the state. */
type Prepare = (path: string, query: string) => Promise<() => void>;
let prepare: Prepare = async () => () => {};
export const beforeVisit = (next: Prepare) => void (prepare = next);

/** The order of the pages in the navigation. */
const rank = (path: string) => ["/inbox", "/", "/b", "/team", "/archive", "/planner", "/notifications", "/settings"].findIndex(
    (page) => path === page || (page === "/b" && boardOf(path)) || (page === "/team" && teamOf(path)),
  );

/** An element that the person can see now. */
function visible(selector: string): Element | null {
  return [...document.querySelectorAll(selector)].find((element) => element.checkVisibility() && inView(element)) ?? null;
}

function inView(element: Element): boolean {
  const { top, bottom, left, right } = element.getBoundingClientRect();
  return bottom > 0 && right > 0 && top < innerHeight && left < innerWidth;
}

let turn = 0;

async function show({ animate = true } = {}) {
  const mine = ++turn;
  const [path, search] = [location.pathname, location.search];
  // The data comes first, so that the new page is complete when it appears.
  const apply = await prepare(path, search);
  if (mine !== turn) return;
  const update = () => {
    apply();
    route.path = path;
    route.query = search;
  };
  if (!animate) return update();

  const old = { path: route.path, card: cardOf(route.query) };
  const card = cardOf(search);
  if (path === old.path) {
    // From the Inbox at the other side, the card would fly over the whole page. Its pane slides in from the edge.
    const tile = (id: number) => visible(`main [data-item="card-${id}"]`);
    if (card && !old.card) return transition(update, { kind: "card-open", morph: { name: "card", from: tile(card) } });
    if (!card && old.card) return transition(update, { kind: "card-close", morph: { name: "card", to: () => tile(old.card!) } });
    if (card !== old.card) return transition(update, { kind: "card" });
    return transition(update);
  }
  const tile = (path: string) => visible(`[data-board="${boardOf(path)}"]`);
  if (old.path === "/" && boardOf(path)) return transition(update, { kind: "board", morph: { name: "board", from: tile(path) } });
  if (path === "/" && boardOf(old.path)) return transition(update, { kind: "board", morph: { name: "board", to: () => tile(old.path) } });
  return transition(update, { kind: "page", direction: Math.sign(rank(path) - rank(old.path)) as -1 | 0 | 1 });
}

/** Links to cards in texts. From there, "back" returns to the card with the text. */
export const mentionLinks = ".cf-markdown, .mentions";

/** The number of entries in the history from a page without a card to the card of the next address. */
function cardsAfter(url: string): number | undefined {
  const next = new URL(url, location.href);
  if (cardOf(next.search) === null) return undefined;
  if (cardOf(location.search) === null || next.pathname !== location.pathname) return 1;
  // The first page of this window can have a card. Then no entry is without one.
  return history.state?.cards && history.state.cards + 1;
}

export function go(url: string, replace = false) {
  if (url === location.pathname + location.search) return;
  if (replace) history.replaceState(history.state, "", url);
  else history.pushState({ cards: cardsAfter(url) }, "", url);
  void show();
}

/** This page with other fields in the query. An empty value removes the field. */
function withQuery(fields: Record<string, string>): string {
  const next = new URLSearchParams(route.query);
  for (const [name, value] of Object.entries(fields)) {
    if (value) next.set(name, value);
    else next.delete(name);
  }
  return route.path + (next.size > 0 ? `?${next}` : "");
}

/** Changes the filters of a page. This is not a visit, so it has no animation and no entry in the history. */
export function setQuery(fields: Record<string, string>) {
  history.replaceState(history.state, "", withQuery(fields));
  route.query = location.search;
}

export const cardUrl = (id: number) => withQuery({ card: String(id) });

/** Goes back to the page without a card, so that the back button of a phone does not open the card again. */
export function closeCard() {
  if (history.state?.cards) history.go(-history.state.cards);
  else go(withQuery({ card: "" }), true);
}

// A swipe to go back has its own animation in some browsers.
addEventListener("popstate", (event) => void show({ animate: !event.hasUAVisualTransition }));
addEventListener("click", (event) => {
  const link = (event.target as Element).closest?.("a[href]") as HTMLAnchorElement | null;
  const plain = event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey;
  if (!link || !plain || event.defaultPrevented || link.target || link.hasAttribute("download")) return;
  if (link.origin !== location.origin || /^\/(api|auth|oauth|t)\//.test(link.pathname)) return;
  event.preventDefault();
  // From one card to another one on the board, "back" still closes the pane.
  const replace = cardId() !== null && link.pathname === route.path && !link.closest(mentionLinks);
  go(link.pathname + link.search, replace);
});
