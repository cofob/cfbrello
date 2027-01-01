<!-- The people of a card. -->
<script lang="ts">
  import { Avatar } from "@cofob2/design-system-svelte";
  import type { Person } from "../lib/types";

  let { people, max = 4 }: { people: Pick<Person, "name">[]; max?: number } = $props();

  const names = $derived(people.map(({ name }) => name).join(", "));
</script>

<span class="people" role="img" aria-label={names} title={names}>
  {#each people.slice(0, max) as { name }, index (index)}<Avatar {name} size="sm" aria-hidden="true" />{/each}
  {#if people.length > max}<span class="people__more">+{people.length - max}</span>{/if}
</span>
