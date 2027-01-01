<script lang="ts">
  import { Checkbox, Popover, Stack, Text } from "@cofob2/design-system-svelte";
  import { UserPlus } from "@lucide/svelte";
  import { boardPeople, meFirst } from "../lib/access.svelte";
  import { store } from "../lib/store.svelte";
  import type { LocatedCard } from "../lib/types";
  import People from "./People.svelte";

  let { card }: { card: LocatedCard } = $props();

  $effect(() => {
    void store.revision;
    void boardPeople.load(card.board_id);
  });
  const ids = $derived(card.assignees.map(({ id }) => id));
  const people = $derived(meFirst(boardPeople.get(card.board_id)));
  const toggle = (id: number) =>
    store.updateCard(card.id, { assignee_ids: ids.includes(id) ? ids.filter((old) => old !== id) : [...ids, id] });
</script>

<Popover label="People" placement="bottom">
  {#snippet trigger({ open, expanded, controls })}
    <button type="button" class="picker" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={open}>
      {#if card.assignees.length > 0}
        <People people={card.assignees} />{#if card.assignees.length === 1}{card.assignees[0]!.name}{/if}
      {:else}<UserPlus aria-hidden="true" />People{/if}
    </button>
  {/snippet}
  <Stack gap="sm">
    <ul class="people-choice">
      {#each people as person (person.id)}
        <li>
          <Checkbox
            label={person.id === store.me.user.id ? `${person.name} (you)` : person.name}
            description={`@${person.handle}`}
            checked={ids.includes(person.id)}
            onchange={() => toggle(person.id)}
          />
        </li>
      {/each}
    </ul>
    {#if people.length === 0}<Text size="sm" tone="muted">Loading…</Text>{/if}
  </Stack>
</Popover>
