<script lang="ts">
  import { type CommandGroup, CommandPalette } from "@cofob2/design-system-svelte";
  import { api } from "../lib/api";
  import { go, route } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { SearchHit } from "../lib/types";

  let { open = $bindable(), onAdd }: { open: boolean; onAdd: () => void } = $props();

  async function search(query: string, signal: AbortSignal): Promise<CommandGroup[]> {
    const text = query.trim().toLowerCase();
    const matches = (label: string) => label.toLowerCase().includes(text);
    const pages = [
      { id: "new", label: "New card", shortcut: "n", onSelect: onAdd },
      { id: "inbox", label: "Inbox", onSelect: () => go("/inbox") },
      { id: "boards", label: "Boards", shortcut: "b", onSelect: () => go("/") },
      { id: "planner", label: "Planner", shortcut: "p", onSelect: () => go("/planner") },
      { id: "archive", label: "Archive", onSelect: () => go("/archive") },
      { id: "notifications", label: "Notifications", onSelect: () => go("/notifications") },
      ...store.teams.map((team) => ({ id: `team-${team.id}`, label: `Team ${team.name}`, onSelect: () => go(`/team/${team.id}`) })),
      { id: "settings", label: "Settings", onSelect: () => go("/settings") },
    ];
    const boards = store.boards.map((board) => ({
      id: `board-${board.id}`,
      label: board.name,
      onSelect: () => go(`/b/${board.id}`),
    }));
    const hits = text ? await api.get<SearchHit[]>(`/search?q=${encodeURIComponent(text)}`) : [];
    signal.throwIfAborted();
    const cards = hits.map((hit) => ({
      id: `card-${hit.id}`,
      label: hit.title,
      description: `#${hit.id}, ${hit.board ?? "Inbox"}${hit.board ? `, ${hit.list}` : ""}${hit.snippet === hit.title ? "" : `: ${hit.snippet}`}`,
      onSelect: () => go(`${hit.board_id ? `/b/${hit.board_id}` : route.path}?card=${hit.id}`),
    }));
    return [
      { id: "cards", label: "Cards", commands: cards },
      { id: "boards", label: "Boards", commands: boards.filter(({ label }) => matches(label)) },
      { id: "pages", label: "Actions", commands: pages.filter(({ label }) => matches(label)) },
    ].filter(({ commands }) => commands.length > 0);
  }
</script>

<CommandPalette bind:open {search} label="Search" placeholder="Search cards, boards, and actions" emptyLabel="Nothing found" />
