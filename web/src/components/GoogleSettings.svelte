<!-- The connection to Google Calendar and Google Tasks. Without a client in the configuration, it shows nothing. -->
<script lang="ts">
  import { Alert, Button, Checkbox, Heading, Inline, Section, Stack, Text, useConfirm } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";
  import { timeText } from "../lib/dates";
  import { store } from "../lib/store.svelte";
  import type { GoogleStatus } from "../lib/types";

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
      <Text>Cards with a time go to the calendar "cfbrello", and cards with only a date go to your tasks. New tasks come into the Inbox.</Text>
      {#if status.error}<Alert tone="danger" title="Google has a problem">{status.error}</Alert>{/if}
      {#if status.connected}
        {#if status.calendars.length > 0}
          <Stack gap="xs" role="group" aria-label="Calendars in the planner">
            <Text size="sm" tone="muted">Calendars in the planner</Text>
            {#each status.calendars as calendar (calendar.id)}
              <Checkbox label={calendar.name} bind:checked={() => calendar.shown, (shown) => void show(calendar.id, shown)} />
            {/each}
          </Stack>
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
