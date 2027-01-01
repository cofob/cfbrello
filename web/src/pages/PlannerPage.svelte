<script lang="ts">
  import { Button, Calendar, Heading, Inline, SegmentedControl, Text } from "@cofob2/design-system-svelte";
  import CardTile from "../components/CardTile.svelte";
  import { can } from "../lib/access.svelte";
  import { api } from "../lib/api";
  import { dayTitle, dueState, firstDayOfWeek, isOn, movedStart, timeText, today } from "../lib/dates";
  import { draggable, type DragHandler } from "../lib/drag";
  import { receive, send, shift, transition } from "../lib/motion.svelte";
  import { planner } from "../lib/planner.svelte";
  import { store } from "../lib/store.svelte";

  let dragged = $state<number | null>(null);
  let target = $state<string | null>(null);

  $effect(() => {
    void store.revision;
    void planner.month;
    void planner.own;
    localStorage.setItem("planner", planner.own ? "own" : "all");
    void planner.load();
  });
  $effect(() => {
    void planner.month;
    void planner.loadEvents();
  });
  // Changes from Google come into the cards. Without a connection, this does nothing.
  void api.post("/google/sync").catch(() => {});

  function showMonth(month: string, day = planner.day) {
    if (month === planner.month) return void (planner.day = day);
    const update = () => ([planner.month, planner.day] = [month, day]);
    // The arrow keys move the focus to the new month, so it must be there at once.
    if (document.activeElement?.matches("[data-date]")) update();
    else void transition(update, { kind: "month", direction: month > planner.month ? 1 : -1 });
  }

  const ofDay = (day: string) => planner.cards.filter((card) => isOn(card, day));
  const eventsOf = (day: string) => planner.events.filter((event) => event.start.slice(0, 10) <= day && event.last_day >= day);
  const eventTime = (start: string) => (start.includes("T") ? timeText(new Date(start)) : "All day");
  const groups = $derived([
    { id: "day", title: dayTitle(planner.day), cards: ofDay(planner.day), empty: "Nothing is due on this day." },
    ...(planner.overdue.length > 0 ? [{ id: "overdue", title: "Overdue", cards: planner.overdue.filter((card) => !isOn(card, planner.day)), empty: "" }] : []),
  ].filter(({ id, cards }) => id === "day" || cards.length > 0));

  const cardOf = (id: number) => [...planner.cards, ...planner.overdue].find((card) => card.id === id);

  /** A card on another day gets this day, and keeps its time. Only Google moves events. */
  const drag: DragHandler = {
    pick(from) {
      const element = from.closest("button") ? null : from.closest<HTMLElement>("[data-item]");
      const card = element && cardOf(Number(element.dataset.value));
      return card && !card.from_event && can(card.board_id, "editor") ? element : null;
    },
    start: (element) => (dragged = Number(element.dataset.item!.slice(5))),
    over: (_x, _y, below) => (target = below?.closest<HTMLElement>("[data-date]")?.dataset.date ?? null),
    end(commit) {
      const card = dragged === null ? undefined : cardOf(dragged);
      const place = target;
      target = null;
      if (!commit || !card || !place || card.due!.startsWith(place))
        return document.querySelector<HTMLElement>(`[data-item="card-${dragged}"]:not(.ghost)`);
      const due = place + card.due!.slice(10);
      planner.cards = [...planner.cards.filter(({ id }) => id !== card.id), { ...card, start: movedStart(card, due), due }];
      planner.overdue = planner.overdue.filter(({ id }) => id !== card.id);
      void store.updateCard(card.id, { due });
      return document.querySelector<HTMLElement>(`[data-date="${place}"]`);
    },
    settled: () => (dragged = null),
  };
</script>

<svelte:head><title>Planner · cfbrello</title></svelte:head>

<div class="page planner" data-ghosts {@attach draggable(drag)} data-target={target}>
  <header class="page__header">
    <Heading level={1} size="2xl">Planner</Heading>
    <Inline gap="sm">
      {#if store.boards.some(({ team_id }) => team_id !== null)}
        <SegmentedControl
          label="Cards"
          labelHidden
          size="sm"
          options={[{ value: "own", label: "Mine" }, { value: "all", label: "Everybody" }]}
          bind:value={() => (planner.own ? "own" : "all"), (value) => (planner.own = value === "own")}
        />
      {/if}
      <Button variant="secondary" size="sm" onclick={() => showMonth(today().slice(0, 7), today())}>Today</Button>
    </Inline>
  </header>
  <div class="planner__month">
    <Calendar bind:value={planner.day} bind:month={() => planner.month, showMonth} today={today()} firstDayOfWeek={firstDayOfWeek()} locale="en">
      {#snippet renderDay(date: string)}
        {const due = $derived(ofDay(date))}
        {const events = $derived(eventsOf(date))}
        {const more = $derived(Math.max(0, due.length - 4) + Math.max(0, events.length - Math.max(0, 4 - due.length)))}
        {#if due.length > 0 || events.length > 0 || target === date}
          <span class="planner__marks" data-target={target === date || undefined}>
            {#each due.slice(0, 4) as card (card.id)}
              <span class="planner__mark" data-state={dueState(card.due!, card.done)}>{card.title}</span>
            {/each}
            {#each events.slice(0, Math.max(0, 4 - due.length)) as event (event.id)}
              <span class="planner__mark" data-state="event">{event.title}</span>
            {/each}
            {#if more > 0}<span class="planner__more">+{more}</span>{/if}
            <span class="cf-visually-hidden">{due.length} cards, {events.length} events</span>
          </span>
        {/if}
      {/snippet}
    </Calendar>
  </div>
  <div class="planner__days">
    {#each groups as group (group.id)}
      <section aria-label={group.title}>
        <Heading level={2} size="md">{group.title}</Heading>
        {#if group.id === "day" && eventsOf(planner.day).length > 0}
          <ul class="planner__events">
            {#each eventsOf(planner.day) as event (event.id)}
              <li>
                <Text size="sm" tone="muted">{eventTime(event.start)}</Text>
                {#if event.url}<a href={event.url} target="_blank" rel="noreferrer">{event.title}</a>{:else}<span>{event.title}</span>{/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if group.cards.length === 0}<Text tone="muted">{group.empty}</Text>{/if}
        <ul>
          {#each group.cards as card (card.id)}
            <li
              class="cf-board__card"
              data-item={`card-${card.id}`}
              data-value={card.id}
              data-dragged={dragged === card.id || undefined}
              animate:shift
              in:receive={{ key: card.id }}
              out:send={{ key: card.id, ...(dragged === card.id && { duration: 0 }) }}
            >
              <div class="planner__card">
                <CardTile {card} movable={false} editable={can(card.board_id, "editor")} />
                <Text size="sm" tone="muted">{card.board ? `${card.board} / ${card.list}` : "Inbox"}</Text>
              </div>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
</div>
