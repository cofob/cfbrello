<script lang="ts">
  import { IconButton, Navbar, SkipLink, useMediaQuery, useShortcuts } from "@cofob2/design-system-svelte";
  import { Bell as BellIcon, CalendarDays, Inbox, Kanban, Plus, Search, Settings } from "@lucide/svelte";
  import { fly } from "svelte/transition";
  import { backdrop, look } from "./lib/backdrop";
  import Bell from "./components/Bell.svelte";
  import CardPane from "./components/CardPane.svelte";
  import CardPreview from "./components/CardPreview.svelte";
  import Column from "./components/Column.svelte";
  import ContextMenus from "./components/ContextMenus.svelte";
  import MoveMenu from "./components/MoveMenu.svelte";
  import Palette from "./components/Palette.svelte";
  import QuickAdd from "./components/QuickAdd.svelte";
  import { boardDrag, preview } from "./lib/board-drag.svelte";
  import { draggable } from "./lib/drag";
  import { ms, transition } from "./lib/motion.svelte";
  import { planner } from "./lib/planner.svelte";
  import { beforeVisit, boardOf, cardId, cardOf, closeCard, go, query, route, teamOf } from "./lib/router.svelte";
  import { INBOX, store } from "./lib/store.svelte";
  import ArchivePage from "./pages/ArchivePage.svelte";
  import BoardPage from "./pages/BoardPage.svelte";
  import BoardsPage from "./pages/BoardsPage.svelte";
  import NotificationsPage from "./pages/NotificationsPage.svelte";
  import PlannerPage from "./pages/PlannerPage.svelte";
  import SettingsPage from "./pages/SettingsPage.svelte";
  import TeamPage from "./pages/TeamPage.svelte";

  const phone = useMediaQuery("(max-width: 39.99rem)");
  /** The Inbox stands next to the other pages. An open book-style phone also has space for it. */
  const wide = useMediaQuery("(min-width: 64rem)");
  const folded = useMediaQuery("(horizontal-viewport-segments: 2)");

  let hidden: ReturnType<typeof setTimeout> | undefined;
  let palette = $state(false);
  let add = $state<{ title: string; description: string } | null>(null);
  let inboxOpen = $state(localStorage.getItem("inbox") !== "closed");
  let boardPath = $state("/");

  const boardId = $derived(boardOf(route.path));
  const page = $derived(route.path === "/inbox" ? "inbox" : /^\/(planner|settings|archive|notifications)$/.exec(route.path)?.[1] ?? "boards");
  const teamId = $derived(teamOf(route.path));
  const card = $derived(cardId());
  /** With an open card, a small screen has no space for the Inbox. */
  const inboxPane = $derived(
    inboxOpen && page === "boards" && !teamId && (wide.current || (folded.current && card === null)),
  );

  beforeVisit(async (path, query) => {
    const [show] = await Promise.all([
      store.visit(boardOf(path), cardOf(query)),
      path === "/planner" && !planner.loaded ? planner.load() : null,
    ]);
    return show;
  });
  if (route.path === "/" && !route.query) {
    const last = Number(localStorage.getItem("last-board"));
    const known = store.boards.some(({ id }) => id === last);
    const pages = { boards: "/", inbox: "/inbox", planner: "/planner", last: known ? `/b/${last}` : "/" };
    go(pages[store.me.preferences.start_page], true);
  }
  $effect(() => {
    if (boardId) localStorage.setItem("last-board", String(boardId));
  });
  $effect(() => {
    if (card !== null && store.missing === card) closeCard();
  });
  $effect(() => {
    // The archive was a part of the settings.
    if (route.path === "/settings" && query().get("tab") === "archive") go("/archive", true);
  });
  const toggleInbox = () => transition(() => (inboxOpen = !inboxOpen), { kind: "inbox" });
  $effect(() => localStorage.setItem("inbox", inboxOpen ? "open" : "closed"));
  $effect(() => {
    if (page === "boards" && !teamId) boardPath = route.path;
  });
  $effect(() => {
    // The installed app opens these addresses for its shortcut and for shared text.
    const fields = query();
    if (!fields.has("new") && route.path !== "/share") return;
    const shared = ["title", "text", "url"].map((name) => fields.get(name)?.trim() ?? "").filter(Boolean);
    const [first = "", ...rest] = shared.join("\n\n").split("\n");
    add = { title: first.slice(0, 500), description: rest.join("\n").trim() };
    go("/", true);
  });

  useShortcuts(() => ({
    "mod+k": () => (palette = true),
    "/": () => (palette = true),
    n: () => (add = { title: "", description: "" }),
    b: () => go("/"),
    p: () => go("/planner"),
    i: () => (wide.current || folded.current ? toggleInbox() : go("/inbox")),
  }));

  const tabs = $derived([
    { id: "inbox", href: "/inbox", label: "Inbox", icon: Inbox },
    { id: "boards", href: page === "boards" ? "/" : boardPath, label: "Boards", icon: Kanban },
    { id: "planner", href: "/planner", label: "Planner", icon: CalendarDays },
    { id: "settings", href: "/settings", label: "Settings", icon: Settings },
  ]);
  const inbox = $derived(preview(store.lists).find((list) => list.id === INBOX));
</script>

<svelte:document
  onvisibilitychange={() => {
    clearTimeout(hidden);
    if (document.visibilityState === "visible") store.resume();
    else hidden = setTimeout(() => store.pause(), 60_000);
  }}
/>
<svelte:window onkeydown={(event) => event.key === "Escape" && !event.defaultPrevented && card && closeCard()} />

<div class="app">
  <SkipLink />
  {#if !phone.current}
    <Navbar
      brand="cfbrello"
      collapseAt="never"
      links={tabs.map(({ id, href, label }) => ({ href, label, current: id === page }))}
    >
      {#snippet actions()}
        {#if (wide.current || folded.current) && page === "boards"}
          <IconButton
            label="Inbox"
            variant="ghost"
            aria-pressed={inboxOpen}
            tooltip="bottom"
            shortcut="i"
            onclick={toggleInbox}><Inbox /></IconButton
          >
        {/if}
        <Bell />
        <IconButton label="Search" variant="ghost" tooltip="bottom" shortcut="mod+k" onclick={() => (palette = true)}>
          <Search />
        </IconButton>
        <IconButton label="New card" variant="primary" tooltip="bottom" shortcut="n" onclick={() => (add = { title: "", description: "" })}>
          <Plus />
        </IconButton>
      {/snippet}
    </Navbar>
  {/if}
  {#if !store.online}
    <p class="offline" role="status" transition:fly={{ y: -8, duration: ms(200) }}>
      No connection. You see the last saved state.
    </p>
  {/if}

  <!-- The Inbox and the board have one root, so cards can move between them. -->
  <div class="panes cf-board" data-ghosts data-card={card !== null || undefined} data-inbox={inboxPane || undefined} {@attach draggable(boardDrag)}>
    {#if inboxPane && inbox}
      <aside class="inbox" aria-label="Inbox">
        <Column list={inbox} />
      </aside>
    {/if}
    {#if boardId && store.board}<div class="backdrop" {...backdrop(store.board)}></div>{/if}
    <main id="main-content" tabindex="-1" data-look={boardId && store.board ? look(store.board) : undefined}>
      {#if page === "planner"}
        <PlannerPage />
      {:else if page === "settings"}
        <SettingsPage />
      {:else if page === "archive"}
        <ArchivePage />
      {:else if page === "notifications"}
        <NotificationsPage />
      {:else if teamId}
        {#key teamId}<TeamPage id={teamId} />{/key}
      {:else if page === "inbox"}
        <div class="single">{#if inbox}<Column list={inbox} level={1} filtered />{/if}</div>
      {:else if boardId}
        <BoardPage id={boardId} />
      {:else}
        <BoardsPage />
      {/if}
    </main>
    {#if card !== null}
      <section class="card-pane" aria-label="Card">
        {#if store.card?.id === card}
          {#key card}<CardPane card={store.card} />{/key}
        {/if}
      </section>
    {/if}
    <MoveMenu />
  </div>

  {#if phone.current && store.me.unread > 0 && page !== "notifications" && card === null}
    <a class="unread" href="/notifications"><BellIcon aria-hidden="true" />{store.me.unread} {store.me.unread === 1 ? "notification" : "notifications"}</a>
  {/if}
  {#if phone.current}
    <nav class="tabs" aria-label="Main navigation">
      {#each tabs.slice(0, 2) as tab (tab.id)}{@render link(tab)}{/each}
      <button type="button" class="tabs__add" aria-label="New card" onclick={() => (add = { title: "", description: "" })}>
        <Plus />
      </button>
      {#each tabs.slice(2) as tab (tab.id)}{@render link(tab)}{/each}
    </nav>
  {/if}
</div>

{#snippet link({ id, href, label, icon: Icon }: (typeof tabs)[number])}
  <a {href} aria-current={id === page ? "page" : undefined}><i><Icon aria-hidden="true" /></i><span>{label}</span></a>
{/snippet}

<ContextMenus />
<CardPreview />
<Palette bind:open={palette} onAdd={() => (add = { title: "", description: "" })} />
{#if add}<QuickAdd title={add.title} description={add.description} onClose={() => (add = null)} />{/if}
