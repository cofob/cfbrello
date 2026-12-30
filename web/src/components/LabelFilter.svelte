<!-- Shows only the cards of the page that have one of some labels. -->
<script lang="ts">
  import { Button, Checkbox, IconButton, Popover, Stack } from "@cofob2/design-system-svelte";
  import { Funnel } from "@lucide/svelte";
  import { labelFilter, NO_LABEL, setLabelFilter } from "../lib/filter";
  import { store } from "../lib/store.svelte";

  const filter = $derived(labelFilter());
  const toggle = (id: number) => setLabelFilter(filter.includes(id) ? filter.filter((old) => old !== id) : [...filter, id]);
</script>

<Popover label="Filter by labels" placement="bottom">
  {#snippet trigger({ open, expanded, controls })}
    <IconButton
      label={filter.length > 0 ? `Filter by labels (${filter.length})` : "Filter by labels"}
      variant={filter.length > 0 ? "primary" : "ghost"}
      size="sm"
      aria-haspopup="dialog"
      aria-expanded={expanded}
      aria-controls={controls}
      onclick={open}><Funnel /></IconButton
    >
  {/snippet}
  <Stack gap="md">
    <ul class="label-choice">
      {#each store.labels as label (label.id)}
        <li data-tone={label.color}>
          <Checkbox label={label.name} checked={filter.includes(label.id)} onchange={() => toggle(label.id)} />
        </li>
      {/each}
      <li data-tone="gray"><Checkbox label="No labels" checked={filter.includes(NO_LABEL)} onchange={() => toggle(NO_LABEL)} /></li>
    </ul>
    <Button size="sm" variant="secondary" disabled={filter.length === 0} onclick={() => setLabelFilter([])}>Show all cards</Button>
  </Stack>
</Popover>
