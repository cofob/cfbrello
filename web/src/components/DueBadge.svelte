<script lang="ts">
  import { CalendarClock, Repeat } from "@lucide/svelte";
  import { dueState, periodText } from "../lib/dates";
  import type { Card } from "../lib/types";

  let { card }: { card: Pick<Card, "start" | "due" | "done" | "repeats"> } = $props();

  const state = $derived(dueState(card.due!, card.done));
  const Icon = $derived(card.repeats ? Repeat : CalendarClock);
  const names = { done: "Done", overdue: "Overdue", today: "Due today", later: "Due" };
</script>

<span class="due" data-state={state} title={names[state]}>
  <Icon aria-hidden="true" /><span class="cf-visually-hidden">{names[state]}:</span>{periodText(card)}
</span>
