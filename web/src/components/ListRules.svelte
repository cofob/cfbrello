<!-- The automations of a list. The server applies them, also to changes from MCP. -->
<script lang="ts">
  import { Button, Checkbox, Dialog, NumberField, Select, Stack } from "@cofob2/design-system-svelte";
  import { untrack } from "svelte";
  import { labelsFor } from "../lib/access.svelte";
  import { store } from "../lib/store.svelte";
  import { takes, type List, type Mark, type Takes } from "../lib/types";

  let { list, onClose }: { list: List; onClose: () => void } = $props();

  let mark = $state<string>(untrack(() => list.mark_cards));
  let label = $state(untrack(() => String(list.add_label_id ?? 0)));
  let collects = $state(untrack(() => list.collects_done));
  let archives = $state(untrack(() => list.archive_after_days !== null));
  let taken = $state<string>(untrack(() => list.takes_due));
  let days = $state<number | null>(untrack(() => list.archive_after_days ?? 14));
  const form = $props.id();
  /** A list for done cards cannot take cards by their date. */
  const forDone = $derived(mark === "done" || (collects && mark !== "open"));

  async function save(event: Event) {
    event.preventDefault();
    const patch = {
      mark_cards: mark as Mark,
      add_label_id: Number(label),
      collects_done: collects && mark !== "open",
      takes_due: forDone ? "none" : (taken as Takes),
      archive_after_days: archives ? (days ?? 14) : 0,
    };
    if (await store.updateList(list.id, patch)) onClose();
  }
</script>

<Dialog open title={`Automations of "${list.name}"`} size="sm" onOpenChange={(open) => !open && onClose()}>
  <form id={form} onsubmit={save}>
    <Stack gap="md">
      <Select
        label="When a card comes into this list"
        bind:value={mark}
        options={[
          { value: "keep", label: "Keep its state" },
          { value: "done", label: "Mark it as done" },
          { value: "open", label: "Mark it as not done" },
        ]}
      />
      <Select
        label="Add a label to it"
        bind:value={label}
        options={[{ value: "0", label: "No label" }, ...labelsFor(list.board_id).map(({ id, name }) => ({ value: String(id), label: name }))]}
      />
      <Checkbox
        label="Move done cards here"
        description="A card of this board comes here when it is marked as done. Only one list can do this."
        disabled={mark === "open"}
        bind:checked={() => collects && mark !== "open", (value) => (collects = value)}
      />
      <Select
        label="Take cards by their date"
        description="Cards with a date move between the lists that have this rule. Only one list can take the same days."
        disabled={forDone}
        bind:value={() => (forDone ? "none" : taken), (value) => (taken = value)}
        options={Object.entries(takes).map(([value, label]) => ({ value, label }))}
      />
      <Checkbox
        label="Archive cards automatically"
        description="A card goes to the archive some days after it came into this list. Cards that are here for longer go in a few minutes."
        bind:checked={archives}
      />
      {#if archives}<NumberField label="Days in this list" bind:value={days} min={1} max={3650} required />{/if}
    </Stack>
  </form>
  {#snippet footer()}
    <Button variant="secondary" onclick={onClose}>Cancel</Button>
    <Button type="submit" {form}>Save</Button>
  {/snippet}
</Dialog>
