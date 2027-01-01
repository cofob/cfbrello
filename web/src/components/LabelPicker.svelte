<script lang="ts">
  import { Button, Checkbox, Popover, Stack, TextField } from "@cofob2/design-system-svelte";
  import { Tag } from "@lucide/svelte";
  import { canMakeLabels, labelsFor, teamOfBoard } from "../lib/access.svelte";
  import { api } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import type { Color, Label, LocatedCard } from "../lib/types";
  import ColorPicker from "./ColorPicker.svelte";
  import Labels from "./Labels.svelte";

  let { card }: { card: LocatedCard } = $props();

  let name = $state("");
  let color = $state<Color>("blue");
  const ids = $derived(card.labels.map((label) => label.id));

  const set = (label_ids: number[]) => store.updateCard(card.id, { label_ids });
  const toggle = (id: number) => set(ids.includes(id) ? ids.filter((old) => old !== id) : [...ids, id]);

  async function create(event: Event) {
    event.preventDefault();
    if (!name.trim()) return;
    const label = await store.change(() => api.post<Label>("/labels", { name, color, team_id: teamOfBoard(card.board_id) }));
    if (!label) return;
    name = "";
    await set([...ids, label.id]);
  }
</script>

<Popover label="Labels" placement="bottom">
  {#snippet trigger({ open, expanded, controls })}
    <button type="button" class="picker" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={open}>
      {#if card.labels.length > 0}<Labels labels={card.labels} />{:else}<Tag aria-hidden="true" />Labels{/if}
    </button>
  {/snippet}
  <Stack gap="md">
    <ul class="label-choice">
      {#each labelsFor(card.board_id) as label (label.id)}
        <li data-tone={label.color}>
          <Checkbox label={label.name} checked={ids.includes(label.id)} onchange={() => toggle(label.id)} />
        </li>
      {/each}
    </ul>
    {#if canMakeLabels(card.board_id)}
    <form onsubmit={create}>
      <Stack gap="sm">
        <TextField label="New label" bind:value={name} maxlength={100} />
        <ColorPicker bind:value={color} />
        <Button type="submit" size="sm" variant="secondary">Create label</Button>
      </Stack>
    </form>
    {/if}
  </Stack>
</Popover>
