<script lang="ts">
  import { Button, EmptyState, Heading, IconButton, Inline } from "@cofob2/design-system-svelte";
  import { Archive, Globe, Plus, Star, Users } from "@lucide/svelte";
  import { scale } from "svelte/transition";
  import { boardGroups } from "../lib/groups.svelte";
  import BoardDialog from "../components/BoardDialog.svelte";
  import { backdrop, look } from "../lib/backdrop";
  import { ms, shift } from "../lib/motion.svelte";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";

  /** The team for the new board. Null is only this person. */
  let creating = $state<{ team: number | null } | null>(null);
  const groups = $derived(boardGroups());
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
        <Button variant="secondary" onclick={() => (creating = { team: null })}>
          {#snippet leading()}<Plus aria-hidden="true" />{/snippet}New board
        </Button>
      {/if}
    </Inline>
  </header>
  {#if store.boards.length === 0}
    <EmptyState title="No boards" description="A board has lists, and a list has cards.">
      {#snippet action()}<Button onclick={() => (creating = { team: null })}>Create a board</Button>{/snippet}
    </EmptyState>
  {/if}
  {#each groups as group (group.id)}
    {#if groups.length > 1 || group.id !== "own"}
      <div class="boards__group">
        <Heading level={2} size="md">{#if group.team}<a href={`/team/${group.team.id}`}>{group.name}</a>{:else}{group.name}{/if}</Heading>
        {#if group.team}
          <Button variant="ghost" size="sm" href={`/team/${group.team.id}`}>
            {#snippet leading()}<Users aria-hidden="true" />{/snippet}{group.team.members.length}
          </Button>
          <IconButton label={`New board for ${group.name}`} variant="ghost" size="sm" onclick={() => (creating = { team: group.team!.id })}><Plus /></IconButton>
        {/if}
      </div>
      {#if group.boards.length === 0}<p class="boards__empty">No boards yet</p>{/if}
    {/if}
  <ul class="boards">
    {#each group.boards as board (board.id)}
      <li style:--tile={`tile-${board.id}`} data-tone={board.color} data-look={look(board)} animate:shift in:scale={{ start: 0.94, duration: ms(220) }}>
        <div class="backdrop" data-board={board.id} {...backdrop(board)}></div>
        <a href={`/b/${board.id}`}>{board.name}</a>
        <span>{board.cards} {board.cards === 1 ? "card" : "cards"}{#if board.public}<Globe aria-label="Public" />{/if}</span>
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
  {/each}
</div>

{#if creating}<BoardDialog team={creating.team} onClose={() => (creating = null)} />{/if}
