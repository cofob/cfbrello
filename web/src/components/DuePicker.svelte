<script lang="ts">
  import { Button, Calendar, Inline, Popover, Stack, TimeField } from "@cofob2/design-system-svelte";
  import { CalendarClock } from "@lucide/svelte";
  import { addDays, addMinutes, firstDayOfWeek, today } from "../lib/dates";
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

  /** The start moves with the day. */
  const setDay = (day: string) => store.updateCard(card.id, { due: clock ? `${day}T${clock}` : day });

  function setFrom(time: string) {
    if (!card.due) return;
    const start = time && `${(card.start ?? card.due).slice(0, 10)}T${time}`;
    void store.updateCard(card.id, start > card.due ? { start, due: addMinutes(start, 30) } : { start });
  }

  function setUntil(time: string) {
    const due = time ? `${day}T${time}` : day!;
    // The start stays if it is still before the due date. If not, it moves.
    const stays = time && card.start?.includes("T") && card.start <= due;
    void store.updateCard(card.id, stays ? { start: card.start!, due } : { due });
  }
</script>

{#if card.event_url != null}
  {#if card.event_url}
    <a class="picker" href={card.event_url} target="_blank" rel="noreferrer" title="Open in Google Calendar"><DueBadge {card} /></a>
  {:else}
    <span class="picker"><DueBadge {card} /></span>
  {/if}
{:else}
  <Popover label="Due date" placement="bottom" bind:open>
    {#snippet trigger({ open, expanded, controls })}
      <button type="button" class="picker" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={open}>
        {#if card.due}<DueBadge {card} />{:else}<CalendarClock aria-hidden="true" />Due date{/if}
      </button>
    {/snippet}
    <Stack gap="sm">
      <Inline gap="xs">
        {#each quick as { label, days } (label)}
          <Button size="sm" variant="secondary" onclick={() => setDay(addDays(today(), days))}>{label}</Button>
        {/each}
      </Inline>
      <Calendar value={day} today={today()} firstDayOfWeek={firstDayOfWeek()} locale="en" onValueChange={setDay} />
      <div class="period">
        <TimeField label="From" value={card.start?.slice(11) ?? ""} disabled={!clock} onValueChange={setFrom} />
        <TimeField label="Until" value={clock} disabled={!day} onValueChange={(time) => day && setUntil(time)} />
      </div>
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
{/if}
