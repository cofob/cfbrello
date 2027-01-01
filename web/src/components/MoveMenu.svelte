<!-- Moves cards with the menu of the design system's Board, and with Alt and the arrow keys. -->
<script lang="ts">
  import { boardLabels, createBoardMemory, destroyBoard, handleBoardEvent, updateBoard } from "@cofob2/design-system-css";
  import { onMount } from "svelte";
  import { can } from "../lib/access.svelte";
  import { store } from "../lib/store.svelte";

  const memory = createBoardMemory();
  let menu: HTMLDivElement;
  let notice = $state("");

  const context = () => ({
    root: menu.parentElement!,
    columns: store.lists.filter((list) => can(list.board_id, "editor")).map((list) => ({
      id: String(list.id),
      label: list.name,
      items: list.cards.map((card) => ({ id: String(card.id), label: card.title })),
    })),
    labels: boardLabels,
    drag: null,
    setDrag() {},
    onMove: ({ id, column, before }: { id: string; column: string; before: string | null }) =>
      void store.moveCard(+id, +column, before === null ? null : +before),
    say: (text: string) => (notice = text),
  });

  $effect(() => updateBoard(context(), memory));
  onMount(() => {
    const root = menu.parentElement!;
    const handle = (event: Event) => handleBoardEvent(context(), memory, event);
    root.addEventListener("click", handle);
    root.addEventListener("keydown", handle);
    return () => {
      root.removeEventListener("click", handle);
      root.removeEventListener("keydown", handle);
      destroyBoard(memory);
    };
  });
</script>

<div class="cf-board__menu" bind:this={menu}></div>
<span class="cf-visually-hidden" aria-live="polite">{notice}</span>
