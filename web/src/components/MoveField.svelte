<!-- The place of a card. It also moves the card to a list of another board. -->
<script lang="ts">
  import { Button, Popover, Select, Stack } from "@cofob2/design-system-svelte";
  import { ChevronDown } from "@lucide/svelte";
  import { atLeast } from "../lib/access.svelte";
  import { api } from "../lib/api";
  import { INBOX, store } from "../lib/store.svelte";
  import type { BoardWithLists, LocatedCard } from "../lib/types";

  let { card }: { card: LocatedCard } = $props();

  let open = $state(false);
  let board = $state("");
  let list = $state("");
  let options = $state<{ value: string; label: string }[]>([]);

  $effect(() => {
    if (open) board = String(card.board_id ?? "inbox");
  });
  $effect(() => {
    const id = board;
    if (!open || !id || id === "inbox") return void (options = []);
    void api.get<BoardWithLists>(`/boards/${id}`).then(({ lists }) => {
      if (id !== board) return;
      options = lists.map(({ id, name }) => ({ value: String(id), label: name }));
      list = options.find(({ value }) => value === String(card.list_id))?.value ?? options[0]?.value ?? "";
    });
  });

  async function move() {
    open = false;
    await store.moveCard(card.id, board === "inbox" ? INBOX : Number(list), null);
  }
</script>

<Popover label="Move the card" placement="bottom" bind:open>
  {#snippet trigger({ open, expanded, controls })}
    <button type="button" class="picker picker--place" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={open}>
      <span>{card.board ? `${card.board} / ${card.list}` : "Inbox"}</span><ChevronDown aria-hidden="true" />
    </button>
  {/snippet}
  <Stack gap="sm">
    <Select
      label="Board"
      bind:value={board}
      options={[{ value: "inbox", label: "Inbox" }, ...store.boards.filter(({ role }) => atLeast(role, "editor")).map(({ id, name }) => ({ value: String(id), label: name }))]}
    />
    {#if board !== "inbox"}<Select label="List" bind:value={list} {options} />{/if}
    <Button size="sm" disabled={board !== "inbox" && !list} onclick={move}>Move</Button>
  </Stack>
</Popover>
