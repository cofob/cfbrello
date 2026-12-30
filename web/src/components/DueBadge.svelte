<script lang="ts">
  import { CalendarClock } from "@lucide/svelte";
  import { dueState, dueText } from "../lib/dates";

  let { due, done, icon: Icon = CalendarClock }: { due: string; done: boolean; icon?: typeof CalendarClock } = $props();

  const state = $derived(dueState(due, done));
  const names = { done: "Done", overdue: "Overdue", today: "Due today", later: "Due" };
</script>

<span class="due" data-state={state} title={names[state]}>
  <Icon aria-hidden="true" /><span class="cf-visually-hidden">{names[state]}:</span>{dueText(due)}
</span>
