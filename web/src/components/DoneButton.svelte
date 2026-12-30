<script lang="ts">
  import { Check } from "@lucide/svelte";
  import { store } from "../lib/store.svelte";
  import type { Card } from "../lib/types";

  let { card }: { card: Card } = $props();
</script>

<button
  type="button"
  class="done"
  role="checkbox"
  aria-checked={card.done}
  aria-label={`Done: ${card.title}`}
  onclick={() => store.updateCard(card.id, { done: !card.done })}
>
  <span class="done__circle"><Check aria-hidden="true" /></span>
</button>
