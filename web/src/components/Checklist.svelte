<script lang="ts">
  import { Checkbox, IconButton, Progress, useConfirm } from "@cofob2/design-system-svelte";
  import { Trash2, X } from "@lucide/svelte";
  import { slide } from "svelte/transition";
  import { api } from "../lib/api";
  import { ms, shift } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import type { Checklist, ChecklistItem } from "../lib/types";
  import AddText from "./AddText.svelte";

  let { card, checklist, editable }: { card: number; checklist: Checklist; editable: boolean } = $props();

  const confirm = useConfirm();
  const done = $derived(checklist.items.filter((item) => item.done).length);
  const percent = $derived(checklist.items.length ? Math.round((done / checklist.items.length) * 100) : 0);

  function show(next: Partial<Checklist>) {
    if (!store.card) return;
    const checklists = store.card.checklists.map((old) => (old.id === checklist.id ? { ...old, ...next } : old));
    store.card = { ...store.card, checklists };
  }

  function save(next: Partial<Checklist>) {
    const { name, items } = { ...checklist, ...next };
    return store.change(
      () => api.put(`/cards/${card}/checklists/${checklist.id}`, { name, items }),
      // A new item has no ID before the server answers.
      () => show({ ...next, items: items.filter((item) => item.id !== null) }),
    );
  }

  const replace = (item: ChecklistItem, next: Partial<ChecklistItem>) =>
    checklist.items.map((old) => (old.id === item.id ? { ...old, ...next } : old));

  function check(item: ChecklistItem) {
    void store.change(
      () => api.patch(`/items/${item.id}`, { done: !item.done }),
      () => show({ items: replace(item, { done: !item.done }) }),
    );
  }

  /** Saves a text field when the person leaves it. An empty item goes away. */
  function edit(event: Event & { currentTarget: HTMLInputElement }, item?: ChecklistItem) {
    const text = event.currentTarget.value.trim();
    const old = item ? item.text : checklist.name;
    if (text === old) return;
    if (item) void save({ items: text ? replace(item, { text }) : checklist.items.filter(({ id }) => id !== item.id) });
    else if (text) void save({ name: text });
    else event.currentTarget.value = old;
  }

  const blurOnEnter = (event: KeyboardEvent & { currentTarget: HTMLInputElement }) => {
    if (event.key === "Enter") event.currentTarget.blur();
  };

  async function remove() {
    const sure = checklist.items.length === 0 || (await confirm({ title: `Delete "${checklist.name}"?`, confirmLabel: "Delete", tone: "danger" }));
    if (sure) await store.change(() => api.delete(`/checklists/${checklist.id}`));
  }
</script>

<section class="checklist" aria-label={checklist.name} transition:slide={{ duration: ms(200) }}>
  <div class="checklist__header">
    <input class="plain" aria-label="Checklist name" readonly={!editable} value={checklist.name} maxlength="500" onblur={edit} onkeydown={blurOnEnter} />
    {#if editable}<IconButton label={`Delete ${checklist.name}`} variant="ghost" size="xs" onclick={remove}><Trash2 /></IconButton>{/if}
  </div>
  <Progress value={percent} aria-label={`${checklist.name}: ${done} of ${checklist.items.length} done`} />
  <ul>
    {#each checklist.items as item (item.id)}
      <li animate:shift transition:slide={{ duration: ms(160) }} data-done={item.done || undefined}>
        <Checkbox checked={item.done} disabled={!editable} aria-label={item.text} onchange={() => check(item)} />
        <input class="plain" aria-label="Item" readonly={!editable} value={item.text} maxlength="500" onblur={(event) => edit(event, item)} onkeydown={blurOnEnter} />
        {#if editable}<IconButton
          label={`Delete ${item.text}`}
          variant="ghost"
          size="xs"
          onclick={() => save({ items: checklist.items.filter(({ id }) => id !== item.id) })}><X /></IconButton
        >{/if}
      </li>
    {/each}
  </ul>
  {#if editable}<AddText
    label="Add an item"
    placeholder="What is the next step?"
    onAdd={(text) => save({ items: [...checklist.items, { id: null, text, done: false }] })}
  />{/if}
</section>
