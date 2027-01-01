<!-- The connection to Google Calendar and Google Tasks. Without a client in the configuration, it shows nothing. -->
<script lang="ts">
  import { Alert, Button, Checkbox, Heading, Inline, Section, Select, Stack, Text, useConfirm } from "@cofob2/design-system-svelte";
  import { atLeast, labelsFor, teamOfBoard } from "../lib/access.svelte";
  import { api, ApiError } from "../lib/api";
  import { timeText } from "../lib/dates";
  import { store } from "../lib/store.svelte";
  import type { GoogleCalendar, GoogleStatus } from "../lib/types";

  const confirm = useConfirm();
  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  let status = $state.raw<GoogleStatus | null>(null);
  let syncing = $state(false);

  async function load() {
    try {
      status = await api.get<GoogleStatus>("/google");
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
    }
  }

  async function sync() {
    syncing = true;
    await store.change(() => api.post("/google/sync"));
    await load();
    syncing = false;
  }

  void load().then(() => {
    if (status?.connected && status.synced_at === 0) void sync();
  });

  async function show(id: string, shown: boolean) {
    if (!status) return;
    const calendars = status.calendars.map((calendar) => (calendar.id === id ? { ...calendar, shown } : calendar));
    status = { ...status, calendars };
    await store.change(() => api.patch("/google", { calendars: calendars.filter(({ shown }) => shown).map(({ id }) => id) }));
  }

  /** 0 is no board or no label. */
  async function choose(chosen: GoogleCalendar, board: number, label: number) {
    if (!status) return;
    if (chosen.board_id !== null && board === 0) {
      const sure = await confirm({
        title: `Remove the cards of "${chosen.name}"?`,
        description: "The open cards of this calendar go to the archive. The events stay in Google.",
        confirmLabel: "Remove",
        tone: "danger",
      });
      if (!sure) return void (status = { ...status, calendars: [...status.calendars] });
    }
    const place = { board_id: board || null, label_id: board ? label || null : null };
    const calendars = status.calendars.map((calendar) => (calendar.id === chosen.id ? { ...calendar, ...place } : calendar));
    status = { ...status, calendars };
    const imports = calendars.flatMap(({ id, board_id, label_id }) => (board_id === null ? [] : { id, board_id, label_id }));
    await store.change(() => api.patch("/google", { imports }));
    await sync();
  }

  async function disconnect() {
    const sure = await confirm({
      title: "Disconnect Google?",
      description: "The calendar and the tasks stay in Google, but they do not change anymore.",
      confirmLabel: "Disconnect",
      tone: "danger",
    });
    if (sure) await store.change(() => api.delete("/google"));
    await load();
  }

  const when = (seconds: number) => {
    const time = new Date(seconds * 1000);
    return `${date.format(time)}, ${timeText(time)}`;
  };
</script>

{#if status?.available}
  <Section>
    <Stack gap="sm">
      <Heading level={2} size="md">Google Calendar and Tasks</Heading>
      <Text>Cards with a time go to the calendar "cfbrello", and cards with only a date go to your tasks. Cards of teams go there if you work on them. New tasks come into the Inbox. Events of other calendars can be cards on a board.</Text>
      {#if status.error}<Alert tone="danger" title="Google has a problem">{status.error}</Alert>{/if}
      {#if status.connected}
        {#if status.calendars.length > 0}
          <div class="calendars" role="group" aria-label="Calendars">
            <Text size="sm" tone="muted">In the planner</Text>
            <Text size="sm" tone="muted">Cards on a board</Text>
            <Text size="sm" tone="muted">Label</Text>
            {#each status.calendars as calendar (calendar.id)}
              <Checkbox label={calendar.name} bind:checked={() => calendar.shown, (shown) => void show(calendar.id, shown)} />
              <Select
                size="sm"
                aria-label={`Board for ${calendar.name}`}
                disabled={syncing}
                bind:value={() => String(calendar.board_id ?? 0), (board) => void choose(calendar, Number(board), teamOfBoard(Number(board)) === teamOfBoard(calendar.board_id) ? (calendar.label_id ?? 0) : 0)}
                options={[{ value: "0", label: "No board" }, ...store.boards.filter(({ role }) => atLeast(role, "editor")).map(({ id, name }) => ({ value: String(id), label: name }))]}
              />
              <Select
                size="sm"
                aria-label={`Label for ${calendar.name}`}
                disabled={syncing || calendar.board_id === null}
                bind:value={() => String(calendar.label_id ?? 0), (label) => void choose(calendar, calendar.board_id ?? 0, Number(label))}
                options={[{ value: "0", label: "No label" }, ...labelsFor(calendar.board_id).map(({ id, name }) => ({ value: String(id), label: name }))]}
              />
            {/each}
          </div>
        {/if}
        <Inline gap="sm">
          <Button variant="secondary" size="sm" loading={syncing} onclick={sync}>Sync now</Button>
          <Button variant="ghost" size="sm" onclick={disconnect}>Disconnect</Button>
          {#if status.synced_at > 0}<Text size="sm" tone="muted">Last sync {when(status.synced_at)}</Text>{/if}
        </Inline>
      {:else}
        <div><Button href="/auth/google" size="sm">Connect Google</Button></div>
      {/if}
    </Stack>
  </Section>
{/if}
