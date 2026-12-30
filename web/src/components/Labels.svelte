<script lang="ts">
  import type { Label } from "../lib/types";

  let { labels }: { labels: Label[] } = $props();
</script>

<ul class="labels" aria-label="Labels">
  {#each labels as label (label.id)}<li class="label" data-tone={label.color}>{label.name}</li>{/each}
</ul>
