<script lang="ts">
  import { DropdownMenu, EmptyState, Heading, IconButton, Link, Skeleton } from "@cofob2/design-system-svelte";
  import { ChevronDown, Ellipsis, Star } from "@lucide/svelte";
  import { fade } from "svelte/transition";
  import AddText from "../components/AddText.svelte";
  import BoardDialog from "../components/BoardDialog.svelte";
  import BoardLook from "../components/BoardLook.svelte";
  import Column from "../components/Column.svelte";
  import LabelFilter from "../components/LabelFilter.svelte";
  import { api } from "../lib/api";
  import { archiveUrl } from "../lib/archive";
  import { isDragged, preview } from "../lib/board-drag.svelte";
  import { ms, shift } from "../lib/motion.svelte";
  import { go } from "../lib/router.svelte";
  import { INBOX, store } from "../lib/store.svelte";

  let { id }: { id: number } = $props();

  let editing = $state(false);
  let slow = $state(false);
  const board = $derived(store.board?.id === id ? store.board : null);
  const lists = $derived(preview(store.lists).filter((list) => list.id !== INBOX));

  $effect(() => {
    void id;
    slow = false;
    const timer = setTimeout(() => (slow = true), 300);
    return () => clearTimeout(timer);
  });
</script>

<svelte:head><title>{board?.name ?? "Board"} · cfbrello</title></svelte:head>

{#if board}
  <div class="board">
    <header class="board__header">
      <DropdownMenu
        placement="bottom"
        items={store.boards.map(({ id, name }) => ({ id: String(id), label: name, type: "radio" as const, checked: id === board.id }))}
        onSelect={({ id }) => go(`/b/${id}`)}
      >
        {#snippet trigger({ open, expanded, controls })}
          <button type="button" class="picker picker--title" aria-haspopup="menu" aria-expanded={expanded} aria-controls={controls} onclick={() => open()}>
            <Heading level={1} size="lg">{board.name}</Heading><ChevronDown aria-label="Other boards" />
          </button>
        {/snippet}
      </DropdownMenu>
      <IconButton
        label={board.starred ? "Remove the star" : "Star"}
        variant="ghost"
        size="sm"
        aria-pressed={board.starred}
        onclick={() => store.updateBoard(id, { starred: !board.starred })}
      >
        <Star fill={board.starred ? "currentColor" : "none"} />
      </IconButton>
      <LabelFilter />
      <BoardLook {board} />
      <DropdownMenu
        placement="bottom"
        items={[
          { id: "edit", label: "Rename" },
          { id: "archived", label: "Archived cards" },
          { id: "archive", label: "Archive", destructive: true },
        ]}
        onSelect={({ id }) => {
          if (id === "edit") editing = true;
          else if (id === "archived") go(archiveUrl(board.id));
          else void store.archiveBoard(board);
        }}
      >
        {#snippet trigger({ open, expanded, controls })}
          <IconButton label="Board actions" variant="ghost" size="sm" aria-haspopup="menu" aria-expanded={expanded} aria-controls={controls} onclick={() => open()}>
            <Ellipsis />
          </IconButton>
        {/snippet}
      </DropdownMenu>
    </header>
    {#key board.id}
      <div class="lists" data-scroll="x">
        {#each lists as list (list.id)}
          {const dragged = $derived(isDragged("list", list.id))}
          <div
            class="lists__item"
            data-item={`list-${list.id}`}
            data-dragged={dragged || undefined}
            animate:shift={{ still: dragged }}
            in:fade={{ duration: ms(200) }}
            out:fade={{ duration: ms(120) }}
          >
            <Column {list} filtered />
          </div>
        {/each}
        <div class="lists__item lists__new">
          <AddText label="Add a list" placeholder="Name of the list" onAdd={(name) => store.change(() => api.post(`/boards/${id}/lists`, { name }))} />
        </div>
      </div>
    {/key}
  </div>
{:else if slow}
  {#if store.boards.some((board) => board.id === id)}
    <div class="lists" aria-busy="true">
      {#each [9, 6, 4] as height (height)}<div class="lists__item"><Skeleton height={`${height * 2.5}rem`} /></div>{/each}
    </div>
  {:else}
    <div class="center">
      <EmptyState title="No such board" description="It is archived or deleted.">
        {#snippet action()}<Link href="/">All boards</Link>{/snippet}
      </EmptyState>
    </div>
  {/if}
{/if}

{#if editing && board}<BoardDialog {board} onClose={() => (editing = false)} />{/if}
