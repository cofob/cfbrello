import { query, setQuery } from "./router.svelte";
import { store } from "./store.svelte";
import type { Card } from "./types";

/** In a filter, this stands for cards without labels or without people. */
export const NONE = 0;

export interface Filter {
  labels: number[];
  people: number[];
}
export const noFilter: Filter = { labels: [], people: [] };
export const isActive = ({ labels, people }: Filter) => labels.length > 0 || people.length > 0;

/** The filter in the address of the page. What is deleted does not count, or it would hide all cards. */
export function cardFilter(): Filter {
  const read = (name: string, known: { id: number }[]) => {
    const ids = query().get(name)?.split(",").map(Number) ?? [];
    return ids.filter((id) => id === NONE || known.some((item) => item.id === id));
  };
  return { labels: read("labels", store.labels), people: read("people", store.people) };
}

export const setFilter = ({ labels, people }: Filter) => setQuery({ labels: labels.join(), people: people.join() });

const fits = (items: { id: number }[], wanted: number[]) =>
  wanted.length === 0 || (items.length === 0 ? wanted.includes(NONE) : items.some(({ id }) => wanted.includes(id)));

/** A card needs one of the labels and one of the people. An empty filter shows all cards. */
export const passes = ({ labels, assignees }: Pick<Card, "labels" | "assignees">, filter: Filter) =>
  fits(labels, filter.labels) && fits(assignees, filter.people);
