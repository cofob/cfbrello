<!-- The menus of a right click on a card, on a board in the list, and on the empty area of the open board. -->
<script lang="ts">
  import { getContextMenuPosition, type MenuPosition } from "@cofob2/design-system-css";
  import { ContextMenu, toast } from "@cofob2/design-system-svelte";
  import { archiveUrl } from "../lib/archive";
  import { addDays, today } from "../lib/dates";
  import { can, labelsFor } from "../lib/access.svelte";
  import { planner } from "../lib/planner.svelte";
  import { cardId, cardUrl, closeCard, go, route } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import { colors, type Board, type Card, type LocatedCard } from "../lib/types";
  import BoardDialog from "./BoardDialog.svelte";
  import ShareDialog from "./ShareDialog.svelte";

  let position = $state.raw<MenuPosition | null>(null);
  let target = $state.raw<{ kind: "card" | "board"; id: number } | null>(null);
  let renaming = $state.raw<Board | null>(null);
  let sharing = $state.raw<Board | null>(null);

  function find(element: Element): typeof target {
    const card = element.closest<HTMLElement>("[data-item^=card]");
    if (card) return { kind: "card", id: Number(card.dataset.value) };
    const tile = element.closest(".boards li")?.querySelector<HTMLElement>("[data-board]");
    if (tile) return { kind: "board", id: Number(tile.dataset.board) };
    const empty = element.closest(".board") && !element.closest(".column, button, input, .cf-menu, [popover]");
    return empty && store.board ? { kind: "board", id: store.board.id } : null;
  }

  function open(event: MouseEvent) {
    if (event.defaultPrevented) return;
    const found = find(event.target as Element);
    const place = found && getContextMenuPosition(event);
    if (!place) return;
    event.preventDefault();
    target = found;
    position = place;
  }

  const item = (id: string, label: string, run: () => unknown, more = {}) => ({ id, label, run, ...more });
  const links = (url: string) => [
    item("open", "Open", () => go(url)),
    item("tab", "Open in new tab", () => window.open(url, "_blank")),
  ];

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast({ title: `${text} is copied`, tone: "success" });
    } catch {
      toast({ title: "The browser did not allow the copy", tone: "danger" });
    }
  }

  function cardItems(card: Card) {
    const update = (patch: Parameters<typeof store.updateCard>[1]) => store.updateCard(card.id, patch);
    // Another day keeps the time.
    const due = (id: string, label: string, days: number) =>
      item(id, label, () => update({ due: addDays(today(), days) + (card.due?.slice(10) ?? "") }));
    const labels = card.labels.map(({ id }) => id);
    const toggle = (id: number) => update({ label_ids: labels.includes(id) ? labels.filter((old) => old !== id) : [...labels, id] });
    const board = "board_id" in card ? (card as LocatedCard).board_id : (store.lists.find(({ id }) => id === card.list_id)?.board_id ?? null);
    const known = labelsFor(board);
    const lists = store.lists.filter((list) => list.id !== card.list_id && can(list.board_id, "editor"));
    const open = { id: "links", items: [...links(cardUrl(card.id)), item("copy", `Copy #${card.id}`, () => copy(`#${card.id}`))] };
    if (!can(board, "editor")) return [open];
    return [
      open,
      {
        id: "edit",
        items: [
          item("done", card.done ? "Mark as not done" : "Mark as done", () => update({ done: !card.done })),
          {
            id: "labels",
            label: "Labels",
            disabled: known.length === 0,
            submenu: known.map(({ id, name }) =>
              item(`label-${id}`, name, () => toggle(id), { type: "checkbox", checked: labels.includes(id), keepOpen: true }),
            ),
          },
          {
            id: "due",
            label: "Due date",
            // Only Google changes the dates of an event.
            disabled: card.from_event,
            submenu: [
              due("today", "Today", 0),
              due("tomorrow", "Tomorrow", 1),
              due("week", "In a week", 7),
              item("never", "No date", () => update({ due: "" }), { disabled: !card.due }),
            ],
          },
          {
            id: "move",
            label: "Move to",
            disabled: lists.length === 0,
            submenu: lists.map(({ id, name }) => item(`list-${id}`, name, () => store.moveCard(card.id, id, null))),
          },
        ],
      },
      { id: "end", items: [item("archive", "Archive", () => archive(card), { destructive: true })] },
    ];
  }

  async function archive(card: Card) {
    await store.archiveCard(card);
    if (cardId() === card.id) closeCard();
  }

  function boardItems(board: Board) {
    const url = `/b/${board.id}`;
    const isAdmin = can(board.id, "admin");
    return [
      ...(route.path === url ? [] : [{ id: "links", items: links(url) }]),
      {
        id: "edit",
        items: [
          item("star", board.starred ? "Remove the star" : "Star", () => store.updateBoard(board.id, { starred: !board.starred })),
          ...(isAdmin ? [item("rename", "Rename", () => (renaming = board))] : []),
          item("share", "Share", () => (sharing = board)),
          item("archived", "Archived cards", () => go(archiveUrl(board.id))),
          ...(isAdmin ? [{
            id: "color",
            label: "Color",
            submenu: colors.map((color) =>
              item(color, color[0]!.toUpperCase() + color.slice(1), () => store.updateBoard(board.id, { color }), {
                type: "radio",
                checked: color === board.color,
              }),
            ),
          }] : []),
        ],
      },
      ...(isAdmin ? [{ id: "end", items: [item("archive", "Archive", () => store.archiveBoard(board), { destructive: true })] }] : []),
    ];
  }

  const card = $derived(
    target?.kind === "card"
      ? [...store.lists.flatMap((list) => list.cards), ...planner.cards, ...planner.overdue].find(({ id }) => id === target?.id)
      : undefined,
  );
  const board = $derived(target?.kind === "board" ? store.boards.find(({ id }) => id === target?.id) : undefined);
</script>

<svelte:document oncontextmenu={open} />

<ContextMenu
  label={card?.title ?? board?.name ?? "Actions"}
  items={card ? cardItems(card) : board ? boardItems(board) : []}
  bind:position
  onSelect={(selected) => (selected as ReturnType<typeof item>).run()}
/>
{#if renaming}<BoardDialog board={renaming} onClose={() => (renaming = null)} />{/if}
{#if sharing}<ShareDialog board={store.boards.find(({ id }) => id === sharing!.id) ?? sharing} onClose={() => (sharing = null)} />{/if}
