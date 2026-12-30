import { query, setQuery } from "./router.svelte";
import { store } from "./store.svelte";
import type { Card } from "./types";

/** In the filter, this stands for cards without labels. */
export const NO_LABEL = 0;

/** The labels in the address of the page. Deleted labels do not count, or they would hide all cards. */
export function labelFilter(): number[] {
  const ids = query().get("labels")?.split(",").map(Number) ?? [];
  return ids.filter((id) => id === NO_LABEL || store.labels.some((label) => label.id === id));
}

export const setLabelFilter = (ids: number[]) => setQuery({ labels: ids.join() });

/** A card needs one of the labels. An empty filter shows all cards. */
export const passes = ({ labels }: Pick<Card, "labels">, filter: number[]) =>
  filter.length === 0 || (labels.length === 0 ? filter.includes(NO_LABEL) : labels.some(({ id }) => filter.includes(id)));
