<script lang="ts">
  import { colors, type Color } from "../lib/types";

  let { value = $bindable(), label = "Color" }: { value: Color; label?: string } = $props();
  const name = $props.id();
</script>

<fieldset class="colors">
  <legend class="cf-field__label">{label}</legend>
  {#each colors as color (color)}
    <label data-tone={color} title={color}>
      <input type="radio" {name} value={color} bind:group={value} aria-label={color} />
    </label>
  {/each}
</fieldset>
