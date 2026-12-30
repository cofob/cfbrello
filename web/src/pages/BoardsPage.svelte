<script lang="ts">
  import { Button, EmptyState, Heading, IconButton, Inline } from "@cofob2/design-system-svelte";
  import { Archive, Plus, Star } from "@lucide/svelte";
  import { scale } from "svelte/transition";
  import BoardDialog from "../components/BoardDialog.svelte";
  import { backdrop, look } from "../lib/backdrop";
  import { ms, shift } from "../lib/motion.svelte";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";

  let creating = $state(false);
</script>

<svelte:head><title>Boards · cfbrello</title></svelte:head>

<div class="page">
  <header class="page__header">
    <Heading level={1} size="2xl">Boards</Heading>
    <Inline gap="sm">
      <Button variant="ghost" onclick={() => go("/archive")}>
        {#snippet leading()}<Archive aria-hidden="true" />{/snippet}Archive
      </Button>
      {#if store.boards.length > 0}
        <Button variant="secondary" onclick={() => (creating = true)}>
          {#snippet leading()}<Plus aria-hidden="true" />{/snippet}New board
        </Button>
      {/if}
    </Inline>
  </header>
  {#if store.boards.length === 0}
    <EmptyState title="No boards" description="A board has lists, and a list has cards.">
      {#snippet action()}<Button onclick={() => (creating = true)}>Create a board</Button>{/snippet}
    </EmptyState>
  {/if}
  <ul class="boards">
    {#each store.boards as board (board.id)}
      <li style:--tile={`tile-${board.id}`} data-tone={board.color} data-look={look(board)} animate:shift in:scale={{ start: 0.94, duration: ms(220) }}>
        <div class="backdrop" data-board={board.id} {...backdrop(board)}></div>
        <a href={`/b/${board.id}`}>{board.name}</a>
        <span>{board.cards} {board.cards === 1 ? "card" : "cards"}</span>
        <IconButton
          label={board.starred ? `Remove the star from ${board.name}` : `Star ${board.name}`}
          variant="ghost"
          size="sm"
          aria-pressed={board.starred}
          onclick={() => store.updateBoard(board.id, { starred: !board.starred })}
        >
          <Star fill={board.starred ? "currentColor" : "none"} />
        </IconButton>
      </li>
    {/each}
  </ul>
</div>

{#if creating}<BoardDialog onClose={() => (creating = false)} />{/if}
