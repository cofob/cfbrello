<!-- The labels of a team, or without one those of this person. -->
<script lang="ts">
  import { Button, IconButton, Inline, Stack, TextField, useConfirm } from "@cofob2/design-system-svelte";
  import { Trash2 } from "@lucide/svelte";
  import { api } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import type { Color, Label } from "../lib/types";
  import ColorPicker from "./ColorPicker.svelte";

  let { team = null }: { team?: number | null } = $props();

  const confirm = useConfirm();
  let editing = $state<{ id: number | null; name: string; color: Color } | null>(null);
  const labels = $derived(store.labels.filter((label) => label.team_id === team));

  async function save(event: Event) {
    event.preventDefault();
    if (!editing?.name.trim()) return;
    const { id, ...body } = editing;
    const saved = await store.change(() => (id ? api.put<Label>(`/labels/${id}`, body) : api.post<Label>("/labels", { ...body, team_id: team })));
    if (saved) editing = null;
  }

  async function remove(label: Label) {
    const sure = await confirm({
      title: `Delete the label "${label.name}"?`,
      description: "It goes away from all cards.",
      confirmLabel: "Delete",
      tone: "danger",
    });
    if (sure) await store.change(() => api.delete(`/labels/${label.id}`));
  }
</script>

<Stack gap="md">
  <ul class="label-list">
    {#each labels as label (label.id)}
      <li>
        <span class="label" data-tone={label.color}>{label.name}</span>
        <Button variant="ghost" size="sm" onclick={() => (editing = { id: label.id, name: label.name, color: label.color })}>Edit</Button>
        <IconButton label={`Delete ${label.name}`} variant="ghost" size="sm" onclick={() => remove(label)}><Trash2 /></IconButton>
      </li>
    {/each}
  </ul>
  {#if editing}
    <form onsubmit={save}>
      <Stack gap="sm">
        <TextField label="Name" bind:value={editing.name} required maxlength={100} />
        <ColorPicker bind:value={editing.color} />
        <Inline gap="sm">
          <Button type="submit" size="sm">Save</Button>
          <Button variant="ghost" size="sm" onclick={() => (editing = null)}>Cancel</Button>
        </Inline>
      </Stack>
    </form>
  {:else}
    <div><Button variant="secondary" size="sm" onclick={() => (editing = { id: null, name: "", color: "blue" })}>New label</Button></div>
  {/if}
</Stack>
