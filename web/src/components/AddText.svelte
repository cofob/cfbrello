<!-- A button that becomes a small form. It stays open, so that several items can be added. -->
<script lang="ts">
  import { Button, IconButton } from "@cofob2/design-system-svelte";
  import { Plus, X } from "@lucide/svelte";
  import { tick } from "svelte";
  import { slide } from "svelte/transition";
  import { ms } from "../lib/motion.svelte";

  let { label, placeholder, onAdd }: { label: string; placeholder: string; onAdd: (text: string) => unknown } =
    $props();

  let open = $state(false);
  let text = $state("");
  let form = $state<HTMLFormElement>();

  async function add(event?: Event) {
    event?.preventDefault();
    const value = text.replaceAll(/\s+/gu, " ").trim();
    if (!value) return;
    text = "";
    await onAdd(value);
    await tick();
    form?.scrollIntoView({ block: "nearest" });
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter" && !event.isComposing) void add(event);
    if (event.key === "Escape") {
      event.preventDefault();
      open = false;
    }
  }

  function leave(event: FocusEvent) {
    if (!text.trim() && !form?.contains(event.relatedTarget as Node | null)) open = false;
  }
</script>

{#if open}
  <form class="add" bind:this={form} onsubmit={add} onfocusout={leave} transition:slide={{ duration: ms(160) }}>
    <textarea
      class="cf-input"
      rows="2"
      aria-label={label}
      {placeholder}
      maxlength="500"
      enterkeyhint="send"
      bind:value={text}
      onkeydown={keydown}
      {@attach (area) => area.focus()}
    ></textarea>
    <div class="add__actions">
      <Button type="submit" size="sm">Add</Button>
      <IconButton label="Cancel" variant="ghost" size="sm" onclick={() => (open = false)}><X /></IconButton>
    </div>
  </form>
{:else}
  <button type="button" class="add-button" onclick={() => (open = true)}><Plus aria-hidden="true" />{label}</button>
{/if}
