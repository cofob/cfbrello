<!-- A person in a list. -->
<script lang="ts">
  import { Avatar } from "@cofob2/design-system-svelte";
  import { store } from "../lib/store.svelte";
  import type { Person } from "../lib/types";

  let { person, note }: { person: Person; note?: string | undefined } = $props();
</script>

<Avatar name={person.name} size="sm" aria-hidden="true" />
<div class="rows__text">
  <span>{person.name}{person.id === store.me.user.id ? " (you)" : ""}</span>
  <small>@{person.handle}{note ? `, ${note}` : ""}</small>
</div>
