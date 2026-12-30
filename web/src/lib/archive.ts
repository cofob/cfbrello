import type { useConfirm } from "@cofob2/design-system-svelte";
import { api } from "./api";
import { store } from "./store.svelte";

/** Something in the archive, by its path in the API. */
export const restore = (path: string) => store.change(() => api.patch(path, { archived: false }));

export async function removeForever(confirm: ReturnType<typeof useConfirm>, path: string, name: string) {
  const sure = await confirm({
    title: `Delete "${name}" forever?`,
    description: "All cards, comments, and attachments in it are also deleted. This cannot be undone.",
    confirmLabel: "Delete",
    tone: "danger",
  });
  if (sure) await store.change(() => api.delete(path));
}

/** The address of the archive with only the cards of a board or a list. */
export function archiveUrl(board: number | null, list?: number): string {
  const fields = new URLSearchParams();
  if (board !== null) fields.set("board", String(board));
  if (list !== undefined) fields.set("list", String(list));
  return `/archive?${fields}`;
}
