import { parseMarkdown } from "@cofob2/design-system-markdown";
import type { MessageSuggestion } from "@cofob2/design-system-svelte";
import { SvelteMap } from "svelte/reactivity";
import { api, ApiError } from "./api";
import { cardUrl } from "./router.svelte";
import type { LocatedCard, Person, SearchHit } from "./types";

/** `#123` in a description or a comment is a link to card 123. The server and the app have the same rule. */
const mention = /(?<![\p{L}\p{N}_#&/])#(\d{1,15})(?![\p{L}\p{N}_])/gu;

/** `@anna` tells Anna about the text. The server and the app have the same rule. */
const person = /(?<![\p{L}\p{N}_@/.+-])@([a-zA-Z0-9_.-]*[a-zA-Z0-9])/gu;
export const mentionsPeople = (text: string) => text.search(person) >= 0;

type Tree = ReturnType<typeof parseMarkdown>;
type Node = Tree | Tree["children"][number];

export const mentionedIds = (text: string) => [...new Set([...text.matchAll(mention)].map((match) => Number(match[1])))];
export const placeOf = (card: LocatedCard) => (card.board ? `${card.board} / ${card.list}` : "Inbox");

/** The mentioned cards that this window knows. */
class Mentions {
  #cards = new SvelteMap<number, LocatedCard>();
  #wanted = new Set<number>();

  get = (id: number) => this.#cards.get(id);

  /** Loads cards. All texts of a page need only one request. */
  load(ids: number[]) {
    if (ids.length === 0) return;
    if (this.#wanted.size === 0) queueMicrotask(() => void this.#send());
    for (const id of ids) this.#wanted.add(id);
  }

  async #send() {
    const ids = [...this.#wanted].sort((a, b) => a - b);
    this.#wanted.clear();
    // The server takes 200 IDs at once.
    for (let start = 0; start < ids.length; start += 200) {
      const part = ids.slice(start, start + 200);
      try {
        const cards = new Map((await api.get<LocatedCard[]>(`/cards?ids=${part.join()}`)).map((card) => [card.id, card]));
        for (const id of part) {
          const card = cards.get(id);
          if (!card) this.#cards.delete(id);
          else if (JSON.stringify(card) !== JSON.stringify(this.#cards.get(id))) this.#cards.set(id, card);
        }
      } catch (error) {
        // The numbers stay text until the next refresh.
        if (!(error instanceof ApiError)) throw error;
      }
    }
  }
}
export const mentions = new Mentions();

/** A card for a link. Public boards know less about their cards. */
type Linked = Pick<LocatedCard, "id" | "title" | "done">;

/** Reads Markdown, makes links from the numbers of known cards, and marks known people, but not in code and links. */
export function withMentions(source: string, find: (id: number) => Linked | undefined, people: Person[] = []): Tree {
  const handles = new Set(people.map(({ handle }) => handle));
  const tree = parseMarkdown(source);
  const stack: Node[] = [tree];
  for (let node = stack.pop(); node; node = stack.pop()) {
    if (!("children" in node) || node.type === "link" || node.type === "linkReference") continue;
    const parent = node as { children: Node[] };
    // Not the new nodes: they contain the same text again.
    stack.push(...parent.children);
    parent.children = parent.children.flatMap((child) =>
      child.type === "text"
        ? split(child.value, find).flatMap((part) => (part.type === "text" ? splitPeople(part.value, handles) : part))
        : child,
    );
  }
  return tree;
}

function splitPeople(text: string, handles: Set<string>): Node[] {
  const nodes: Node[] = [];
  let end = 0;
  for (const match of text.matchAll(person)) {
    if (!handles.has(match[1]!.toLowerCase())) continue;
    if (match.index > end) nodes.push({ type: "text", value: text.slice(end, match.index) });
    nodes.push({ type: "strong", children: [{ type: "text", value: match[0] }] });
    end = match.index + match[0].length;
  }
  if (end < text.length || nodes.length === 0) nodes.push({ type: "text", value: text.slice(end) });
  return nodes;
}

function split(text: string, find: (id: number) => Linked | undefined): Node[] {
  const nodes: Node[] = [];
  let end = 0;
  for (const match of text.matchAll(mention)) {
    const card = find(Number(match[1]));
    if (!card) continue;
    if (match.index > end) nodes.push({ type: "text", value: text.slice(end, match.index) });
    const title = { type: "text" as const, value: card.title };
    nodes.push({
      type: "link",
      url: cardUrl(card.id),
      children: [{ type: "text", value: `${match[0]} ` }, card.done ? { type: "delete", children: [title] } : title],
    });
    end = match.index + match[0].length;
  }
  if (end < text.length || nodes.length === 0) nodes.push({ type: "text", value: text.slice(end) });
  return nodes;
}

/** Cards for the text after a `#`, without the card that has the text. */
export async function suggestCards(query: string, signal: AbortSignal, self: number): Promise<MessageSuggestion[]> {
  const hits = await api.get<SearchHit[]>(`/search?q=${encodeURIComponent(query)}`);
  signal.throwIfAborted();
  return hits
    .filter(({ id }) => id !== self)
    .slice(0, 8)
    .map((hit) => ({ id: String(hit.id), label: hit.title, description: `#${hit.id}, ${placeOf(hit)}`, text: `#${hit.id}` }));
}

/** People on a board for the text after an `@`. */
export function suggestPeople(query: string, people: Person[]): MessageSuggestion[] {
  const text = query.toLowerCase();
  return people
    .filter(({ name, handle }) => handle.startsWith(text) || name.toLowerCase().includes(text))
    .slice(0, 8)
    .map(({ id, name, handle }) => ({ id: String(id), label: name, description: `@${handle}`, text: `@${handle}` }));
}
