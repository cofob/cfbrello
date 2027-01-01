<script lang="ts">
  import { Button, Disclosure, EmptyState, Heading, IconButton, SearchField, Select, Tabs, useConfirm } from "@cofob2/design-system-svelte";
  import { Trash2 } from "@lucide/svelte";
  import { untrack } from "svelte";
  import ArchivedCards from "../components/ArchivedCards.svelte";
  import { atLeast } from "../lib/access.svelte";
  import { api, ApiError } from "../lib/api";
  import { removeForever, restore } from "../lib/archive";
  import { isoDate, pastDay } from "../lib/dates";
  import { query, setQuery } from "../lib/router.svelte";
  import { INBOX, store } from "../lib/store.svelte";
  import type { Archive, BoardWithLists, List, Role } from "../lib/types";

  const confirm = useConfirm();
  let archive = $state.raw<Archive>({ boards: [], lists: [], cards: [] });
  /** Lists of the chosen board that are not in the archive. */
  let lists = $state.raw<List[]>([]);
  let open = $state<Record<string, boolean>>({});

  const tab = $derived(query().get("show") ?? "cards");
  const board = $derived(query().get("board") ?? "");
  const list = $derived(query().get("list") ?? "");
  const text = $derived(query().get("q") ?? "");
  let typed = $state(untrack(() => text));
  let timer: ReturnType<typeof setTimeout> | undefined;

  function search(value: string) {
    clearTimeout(timer);
    timer = setTimeout(() => setQuery({ q: value.trim() }), 200);
  }
  $effect(() => () => clearTimeout(timer));

  const ignore = (error: unknown) => {
    if (!(error instanceof ApiError)) throw error;
  };
  $effect(() => {
    void store.revision;
    api.get<Archive>("/archive").then((answer) => (archive = answer), ignore);
  });
  $effect(() => {
    void store.revision;
    const id = board;
    if (!id) return void (lists = []);
    api.get<BoardWithLists>(`/boards/${id}`).then((answer) => {
      if (id === board) lists = answer.lists;
    }, ignore);
  });

  const filter = $derived(new URLSearchParams({ ...(text && { q: text }), ...(board && { board }), ...(list && { list }) }).toString());
  const inbox = "inbox";
  const place = $derived(list === String(INBOX) ? inbox : board);
  const boards = $derived([
    { value: "", label: "All boards" },
    { value: inbox, label: "Inbox" },
    ...store.boards.map(({ id, name }) => ({ value: String(id), label: name })),
    ...archive.boards.map(({ id, name }) => ({ value: String(id), label: `${name} (archived)` })),
  ]);
  const listChoices = $derived([
    { value: "", label: "All lists" },
    ...lists.map(({ id, name }) => ({ value: String(id), label: name })),
    ...archive.lists.filter((list) => String(list.board_id) === board).map(({ id, name }) => ({ value: String(id), label: `${name} (archived)` })),
  ]);
  const choosePlace = (value: string) => setQuery(value === inbox ? { board: "", list: String(INBOX) } : { board: value, list: "" });

  const roleOf = (id: number | null): Role => [...store.boards, ...archive.boards].find((board) => board.id === id)?.role ?? "viewer";
  const boardName = (id: number | null) => [...store.boards, ...archive.boards].find((board) => board.id === id)?.name ?? "";
  const matches = (name: string) => name.toLowerCase().includes(text.toLowerCase());
  const day = (time?: string) => (time ? pastDay(isoDate(new Date(time))) : "");
  const oldLists = $derived(
    archive.lists
      .filter((list) => matches(list.name) && (!place || String(list.board_id) === place))
      .map((list) => ({ path: `/lists/${list.id}`, filter: `list=${list.id}`, name: list.name, facts: `${boardName(list.board_id)}, ${day(list.archived_at)}`, role: roleOf(list.board_id), restorer: "editor" as Role })),
  );
  const oldBoards = $derived(
    archive.boards
      .filter((board) => matches(board.name))
      .map((board) => ({ path: `/boards/${board.id}`, filter: `board=${board.id}`, name: board.name, facts: day(board.archived_at), role: board.role, restorer: "admin" as Role })),
  );
</script>

<svelte:head><title>Archive · cfbrello</title></svelte:head>

<div class="page page--narrow archive">
  <header class="page__header"><Heading level={1} size="2xl">Archive</Heading></header>
  <div class="archive__filters">
    <SearchField label="Search the archive" bind:value={typed} onValueChange={search} />
    {#if tab !== "boards"}
      <Select label="Board" options={boards} bind:value={() => place, choosePlace} />
    {/if}
    {#if tab === "cards" && board}
      <Select label="List" options={listChoices} bind:value={() => list, (value) => setQuery({ list: value })} />
    {/if}
  </div>
  <Tabs
    label="Archive"
    bind:value={() => tab, (show) => setQuery({ show: show === "cards" ? "" : show })}
    tabs={[
      { id: "cards", label: "Cards", content: cards },
      { id: "lists", label: "Lists", content: groupsOfLists },
      { id: "boards", label: "Boards", content: groupsOfBoards },
    ]}
  />
</div>

{#snippet cards()}<ArchivedCards {filter} />{/snippet}
{#snippet groupsOfLists()}{@render groups(oldLists, "No archived lists")}{/snippet}
{#snippet groupsOfBoards()}{@render groups(oldBoards, "No archived boards")}{/snippet}

{#snippet groups(items: typeof oldLists, empty: string)}
  {#if items.length === 0}
    <EmptyState title={empty} />
  {:else}
    <ul class="archive__items archive__groups">
      {#each items as item (item.path)}
        <li>
          <Disclosure class="archive__text" bind:open={() => open[item.path] ?? false, (value) => (open[item.path] = value)}>
            {#snippet heading()}<span>{item.name} <span class="archive__facts">{item.facts}</span></span>{/snippet}
            {#if open[item.path]}<ArchivedCards filter={item.filter} plain />{/if}
          </Disclosure>
          {#if atLeast(item.role, item.restorer)}<Button variant="secondary" size="sm" aria-label={`Restore ${item.name}`} onclick={() => restore(item.path)}>Restore</Button>{/if}
          {#if atLeast(item.role, "admin")}<IconButton label={`Delete ${item.name}`} variant="ghost" size="sm" onclick={() => removeForever(confirm, item.path, item.name)}><Trash2 /></IconButton>{/if}
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}
