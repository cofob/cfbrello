<script lang="ts">
  import { Button, Dialog, Select, Stack, Textarea, TextField, toast } from "@cofob2/design-system-svelte";
  import { can } from "../lib/access.svelte";
  import { go, route } from "../lib/router.svelte";
  import { INBOX, store } from "../lib/store.svelte";

  let { title, description, onClose }: { title: string; description: string; onClose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let [name, text, list] = $state([title, description, String(INBOX)]);
  const form = $props.id();

  async function add(event: Event) {
    event.preventDefault();
    if (!name.trim()) return;
    const card = await store.createCard(Number(list), name, { description: text });
    if (!card) return;
    onClose();
    toast({
      title: "Card added",
      tone: "success",
      action: { label: "Open", onClick: () => go(`${route.path}?card=${card.id}`) },
    });
  }
</script>

<Dialog open title="New card" size="sm" onOpenChange={(open) => !open && onClose()}>
  <form id={form} onsubmit={add}>
    <Stack gap="md">
      <!-- svelte-ignore a11y_autofocus -->
      <TextField label="Title" bind:value={name} required maxlength={500} autofocus enterkeyhint="done" />
      {#if description}<Textarea label="Description" bind:value={text} rows={5} />{/if}
      <Select
        label="List"
        bind:value={list}
        options={store.lists.filter((list) => can(list.board_id, "editor")).map(({ id, name }) => ({ value: String(id), label: name }))}
      />
    </Stack>
  </form>
  {#snippet footer()}
    <Button variant="secondary" onclick={onClose}>Cancel</Button>
    <Button type="submit" {form}>Add card</Button>
  {/snippet}
</Dialog>
