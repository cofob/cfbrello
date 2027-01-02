<script lang="ts">
  import { Button, Checkbox, Dialog, Select, Stack, TextField } from "@cofob2/design-system-svelte";
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { Board, Color } from "../lib/types";
  import ColorPicker from "./ColorPicker.svelte";

  let { board, team = null, onClose }: { board?: Board; team?: number | null; onClose: () => void } = $props();

  let name = $state(untrack(() => board?.name ?? ""));
  let color = $state<Color>("blue");
  let withLists = $state(true);
  /** 0 is a board for only this person. */
  let place = $state(untrack(() => String(team ?? 0)));
  const form = $props.id();

  async function save(event: Event) {
    event.preventDefault();
    if (!name.trim()) return;
    if (board) {
      if (name.trim() === board.name || (await store.updateBoard(board.id, { name }))) onClose();
      return;
    }
    const lists = withLists ? ["Today", "This week", "Later"] : [];
    const created = await store.change(() => api.post<Board>("/boards", { name, color, lists, team_id: Number(place) || null }));
    if (!created) return;
    onClose();
    go(`/b/${created.id}`);
  }
</script>

<Dialog open title={board ? "Rename board" : "New board"} size="sm" onOpenChange={(open) => !open && onClose()}>
  <form id={form} onsubmit={save}>
    <Stack gap="md">
      <!-- svelte-ignore a11y_autofocus -->
      <TextField label="Name" bind:value={name} required maxlength={500} autofocus />
      {#if !board}
        {#if store.teams.length > 0}
          <Select
            label="Who sees it"
            bind:value={place}
            options={[{ value: "0", label: "Only you" }, ...store.teams.map(({ id, name }) => ({ value: String(id), label: `The team ${name}` }))]}
          />
        {/if}
        <ColorPicker bind:value={color} />
        <Checkbox label="Add the lists Today, This week, and Later" bind:checked={withLists} />
      {/if}
    </Stack>
  </form>
  {#snippet footer()}
    <Button variant="secondary" onclick={onClose}>Cancel</Button>
    <Button type="submit" {form}>{board ? "Save" : "Create board"}</Button>
  {/snippet}
</Dialog>
