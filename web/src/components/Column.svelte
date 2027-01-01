<script lang="ts">
  import { DropdownMenu, Heading, IconButton, toast, useConfirm } from "@cofob2/design-system-svelte";
  import { ArrowUpDown, Ellipsis, Zap } from "@lucide/svelte";
  import { archiveUrl } from "../lib/archive";
  import { isDragged } from "../lib/board-drag.svelte";
  import { can } from "../lib/access.svelte";
  import { cardFilter, isActive, noFilter, passes, setFilter } from "../lib/filter";
  import { receive, send, shift } from "../lib/motion.svelte";
  import { go } from "../lib/router.svelte";
  import { INBOX, store } from "../lib/store.svelte";
  import { colors, sorts, type Color, type ListPatch, type ListWithCards, type Sort } from "../lib/types";
  import AddText from "./AddText.svelte";
  import CardTile from "./CardTile.svelte";
  import LabelFilter from "./LabelFilter.svelte";
  import ListRules from "./ListRules.svelte";

  /** `filtered` uses the filter of the page. The Inbox next to a board shows all its cards, so that they can go there. */
  let { list, level = 2, filtered = false }: { list: ListWithCards; level?: 1 | 2; filtered?: boolean } = $props();

  const confirm = useConfirm();
  const titleId = $props.id();
  const all = $derived(store.me.preferences.hide_done ? list.cards.filter((card) => !card.done) : list.cards);
  const filter = $derived(filtered ? cardFilter() : noFilter);
  const active = $derived(isActive(filter));
  const editable = $derived(can(list.board_id, "editor"));
  const cards = $derived(all.filter((card) => passes(card, filter)));
  const isInbox = $derived(list.id === INBOX);
  let renaming = $state(false);
  let editingRules = $state(false);

  const patch = (body: ListPatch) => store.updateList(list.id, body);
  const automated = $derived(list.mark_cards !== "keep" || list.add_label_id !== null || list.collects_done || list.archive_after_days !== null || list.takes_due !== "none");
  /** Puts the list before the previous one or after the next one. */
  function moveList(step: -1 | 1) {
    const lists = store.board?.lists ?? [];
    const index = lists.findIndex(({ id }) => id === list.id);
    void store.moveList(list.id, lists[step < 0 ? index - 1 : index + 2]?.id ?? null);
  }

  const sorting = $derived({
    id: "sort",
    label: "Sort cards",
    submenu: Object.entries(sorts).map(([id, label]) => ({
      id: `sort-${id}`,
      label,
      type: "radio" as const,
      checked: id === list.sort_cards,
    })),
  });
  const actions = $derived.by(() => {
    if (isInbox) return [sorting];
    if (!editable) return [{ id: "archived", label: "Archived cards" }];
    const lists = store.board?.lists ?? [];
    return [
      { id: "rename", label: "Rename" },
      {
        id: "color",
        label: "Color",
        submenu: colors.map((color) => ({
          id: color,
          label: color[0]!.toUpperCase() + color.slice(1),
          type: "radio" as const,
          checked: color === list.color,
        })),
      },
      sorting,
      { id: "rules", label: "Automations" },
      { id: "archived", label: "Archived cards" },
      { id: "left", label: "Move left", disabled: lists[0]?.id === list.id },
      { id: "right", label: "Move right", disabled: lists.at(-1)?.id === list.id },
      { id: "archive", label: "Archive", destructive: true },
    ];
  });

  async function select({ id }: { id: string }) {
    if (id === "rename") renaming = true;
    else if (id === "rules") editingRules = true;
    else if (id === "archived") go(archiveUrl(list.board_id, list.id));
    else if (id.startsWith("sort-")) await patch({ sort_cards: id.slice(5) as Sort });
    else if (id === "left") moveList(-1);
    else if (id === "right") moveList(1);
    else if (id === "archive") {
      const count = list.cards.length;
      const sure =
        count === 0 ||
        (await confirm({
          title: `Archive "${list.name}"?`,
          description: `Its cards (${count}) go with it. You can restore the list from the archive.`,
          confirmLabel: "Archive",
        }));
      if (sure) await patch({ archived: true });
    } else await patch({ color: id as Color });
  }

  async function add(title: string) {
    const card = await store.createCard(list.id, title);
    // The list can give it a label.
    if (card && !passes(card, filter))
      toast({
        title: "The filter hides the new card",
        description: title,
        action: { label: "Show all cards", onClick: () => setFilter(noFilter) },
      });
    return card;
  }

  function rename(event: Event & { currentTarget: HTMLInputElement }) {
    const name = event.currentTarget.value.trim();
    renaming = false;
    if (name && name !== list.name) void patch({ name });
  }

  function focus(input: HTMLInputElement) {
    input.focus();
    input.select();
  }
</script>

<div class="cf-board__column column" data-list={list.id} data-tone={list.color}>
  <div class="cf-board__header" data-handle={isInbox || !editable ? undefined : ""}>
    {#if renaming}
      <input
        class="cf-input"
        aria-label="List name"
        value={list.name}
        maxlength="500"
        {@attach focus}
        onblur={rename}
        onkeydown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
          if (event.key === "Escape") {
            event.preventDefault();
            renaming = false;
          }
        }}
      />
    {:else}
      <Heading {level} size="sm" class="cf-board__title" id={titleId}>{list.name}</Heading>
      <span class="cf-board__count" aria-label={active ? `${cards.length} of ${all.length} cards` : `${cards.length} cards`}>
        {cards.length}{#if active}/{all.length}{/if}
      </span>
    {/if}
    {#if list.sort_cards !== "manual"}
      <span class="column__rules" title={sorts[list.sort_cards]}><ArrowUpDown aria-label={`Sorted: ${sorts[list.sort_cards]}`} /></span>
    {/if}
    {#if automated}<span class="column__rules" title="Automations"><Zap aria-label="Has automations" /></span>{/if}
    {#if filtered && level === 1}<LabelFilter board={null} />{/if}
    <DropdownMenu items={actions} onSelect={select} placement="bottom">
      {#snippet trigger({ open, expanded, controls })}
        <IconButton
          label={`Actions for ${list.name}`}
          variant="ghost"
          size="xs"
          aria-haspopup="menu"
          aria-expanded={expanded}
          aria-controls={controls}
          onclick={() => open()}><Ellipsis /></IconButton
        >
      {/snippet}
    </DropdownMenu>
  </div>
  <!-- svelte-ignore a11y_no_redundant_roles -->
  <ul class="cf-board__list" role="list" aria-labelledby={titleId} data-scroll="y">
    {#each cards as card (card.id)}
      {const dragged = $derived(isDragged("card", card.id))}
      <li
        class="cf-board__card"
        data-item={`card-${card.id}`}
        data-value={card.id}
        data-dragged={dragged || undefined}
        animate:shift={{ still: dragged }}
        in:receive={{ key: card.id, ...(dragged && { duration: 0 }) }}
        out:send={{ key: card.id, ...(dragged && { duration: 0 }) }}
      >
        <CardTile {card} {editable} />
      </li>
    {/each}
  </ul>
  {#if cards.length === 0}<p class="cf-board__empty">{all.length > 0 && active ? "No cards for this filter" : "No cards"}</p>{/if}
  {#if editable}<AddText label="Add a card" placeholder="Title of the card" onAdd={add} />{/if}
</div>
{#if editingRules}<ListRules {list} onClose={() => (editingRules = false)} />{/if}
