<!-- Shows only the cards of the page that have one of some labels and one of some people. -->
<script lang="ts">
  import { Button, Checkbox, Heading, IconButton, Popover, Stack } from "@cofob2/design-system-svelte";
  import { Funnel } from "@lucide/svelte";
  import { boardPeople, labelsFor, meFirst } from "../lib/access.svelte";
  import { cardFilter, isActive, noFilter, NONE, setFilter, type Filter } from "../lib/filter";
  import { store } from "../lib/store.svelte";

  /** Null is the Inbox. */
  let { board }: { board: number | null } = $props();

  const filter = $derived(cardFilter());
  const count = $derived(filter.labels.length + filter.people.length);
  const people = $derived(meFirst(boardPeople.get(board)));

  function toggle(part: keyof Filter, id: number) {
    const ids = filter[part];
    setFilter({ ...filter, [part]: ids.includes(id) ? ids.filter((old) => old !== id) : [...ids, id] });
  }
</script>

<Popover label="Filter cards" placement="bottom">
  {#snippet trigger({ open, expanded, controls })}
    <IconButton
      label={count > 0 ? `Filter cards (${count})` : "Filter cards"}
      variant={count > 0 ? "primary" : "ghost"}
      size="sm"
      aria-haspopup="dialog"
      aria-expanded={expanded}
      aria-controls={controls}
      onclick={open}><Funnel /></IconButton
    >
  {/snippet}
  <Stack gap="md">
    {#if people.length > 1}
      <Heading level={3} size="sm">People</Heading>
      <ul class="people-choice">
        {#each people as person (person.id)}
          <li>
            <Checkbox
              label={person.id === store.me.user.id ? `${person.name} (you)` : person.name}
              checked={filter.people.includes(person.id)}
              onchange={() => toggle("people", person.id)}
            />
          </li>
        {/each}
        <li><Checkbox label="Nobody" checked={filter.people.includes(NONE)} onchange={() => toggle("people", NONE)} /></li>
      </ul>
      <Heading level={3} size="sm">Labels</Heading>
    {/if}
    <ul class="label-choice">
      {#each labelsFor(board) as label (label.id)}
        <li data-tone={label.color}>
          <Checkbox label={label.name} checked={filter.labels.includes(label.id)} onchange={() => toggle("labels", label.id)} />
        </li>
      {/each}
      <li data-tone="gray"><Checkbox label="No labels" checked={filter.labels.includes(NONE)} onchange={() => toggle("labels", NONE)} /></li>
    </ul>
    <Button size="sm" variant="secondary" disabled={!isActive(filter)} onclick={() => setFilter(noFilter)}>Show all cards</Button>
  </Stack>
</Popover>
