<script lang="ts">
  import { Button, Calendar, Inline, Popover, Stack, TimeField } from "@cofob2/design-system-svelte";
  import { CalendarClock } from "@lucide/svelte";
  import { addDays, firstDayOfWeek, today } from "../lib/dates";
  import { store } from "../lib/store.svelte";
  import type { Card } from "../lib/types";
  import DueBadge from "./DueBadge.svelte";

  let { card }: { card: Card } = $props();

  let open = $state(false);
  const day = $derived(card.due?.slice(0, 10) ?? null);
  const clock = $derived(card.due?.slice(11) ?? "");
  const quick = [
    { label: "Today", days: 0 },
    { label: "Tomorrow", days: 1 },
    { label: "In a week", days: 7 },
  ];

  const set = (day: string, time = clock) => store.updateCard(card.id, { due: time ? `${day}T${time}` : day });
</script>

<Popover label="Due date" placement="bottom" bind:open>
  {#snippet trigger({ open, expanded, controls })}
    <button type="button" class="picker" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={open}>
      {#if card.due}<DueBadge due={card.due} done={card.done} />{:else}<CalendarClock aria-hidden="true" />Due date{/if}
    </button>
  {/snippet}
  <Stack gap="sm">
    <Inline gap="xs">
      {#each quick as { label, days } (label)}
        <Button size="sm" variant="secondary" onclick={() => set(addDays(today(), days))}>{label}</Button>
      {/each}
    </Inline>
    <Calendar value={day} today={today()} firstDayOfWeek={firstDayOfWeek()} locale="en" onValueChange={(day) => set(day)} />
    <TimeField label="Time" value={clock} disabled={!day} onValueChange={(time) => day && set(day, time)} />
    {#if day}
      <Button
        size="sm"
        variant="ghost"
        onclick={() => {
          open = false;
          void store.updateCard(card.id, { due: "" });
        }}>Remove the due date</Button
      >
    {/if}
  </Stack>
</Popover>
