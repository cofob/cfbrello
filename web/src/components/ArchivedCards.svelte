<!-- Cards of the archive by the day on which they went there. -->
<script lang="ts">
  import { Button, EmptyState, Heading, IconButton, Spinner, Text, useConfirm } from "@cofob2/design-system-svelte";
  import { ArchiveRestore, CircleCheck, Trash2 } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { can } from "../lib/access.svelte";
  import { api, ApiError } from "../lib/api";
  import { removeForever, restore } from "../lib/archive";
  import { isoDate, pastDay, timeText } from "../lib/dates";
  import { cardUrl } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { ArchivedCard } from "../lib/types";
  import Labels from "./Labels.svelte";

  /** `filter` is the query of the API. With `plain`, the cards belong to one archived list or board. */
  let { filter, plain = false }: { filter: string; plain?: boolean } = $props();

  const confirm = useConfirm();
  let cards = $state.raw<ArchivedCard[]>([]);
  let more = $state(false);
  let status = $state<"loading" | "ready" | "failed">("loading");
  let turn = 0;

  /** Loads pages until this number of cards is there. */
  async function load(count: number, known: ArchivedCard[] = []) {
    const mine = ++turn;
    try {
      let next = known;
      let rest = true;
      while (rest && next.length < count) {
        const page = await api.get<{ cards: ArchivedCard[]; more: boolean }>(`/archive/cards?${filter}&offset=${next.length}`);
        if (mine !== turn) return;
        const ids = new Set(next.map(({ id }) => id));
        next = [...next, ...page.cards.filter(({ id }) => !ids.has(id))];
        rest = page.more && page.cards.length > 0;
      }
      [cards, more, status] = [next, rest, "ready"];
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      if (mine === turn) status = "failed";
    }
  }
  let shown = "";
  $effect(() => {
    void store.revision;
    const same = filter === shown;
    shown = filter;
    void load(same ? Math.max(1, untrack(() => cards.length)) : 1);
  });

  const days = $derived.by(() => {
    const groups = new Map<string, ArchivedCard[]>();
    for (const card of cards) {
      const day = isoDate(new Date(card.archived_at));
      groups.set(day, [...(groups.get(day) ?? []), card]);
    }
    return [...groups];
  });
</script>

{#if status === "loading"}
  <div class="archive__wait"><Spinner label="Loading" /></div>
{:else if status === "failed" && cards.length === 0}
  <Text tone="muted">The cards did not load.</Text>
{:else if cards.length === 0}
  {#if plain}<Text tone="muted">No cards</Text>{:else}<EmptyState title="No archived cards" description="Nothing here matches." />{/if}
{:else}
  {#each days as [day, group] (day)}
    <section class="archive__day" aria-label={pastDay(day)}>
      {#if !plain}<Heading level={2} size="sm">{pastDay(day)}</Heading>{/if}
      <ul class="archive__items">
        {#each group as card (card.id)}
          <li>
            <div class="archive__text">
              <a href={cardUrl(card.id)}>
                {#if card.done}<CircleCheck aria-label="Done" />{/if}{card.title}
              </a>
              <span class="archive__facts">
                {#if !plain}{card.board ? `${card.board} / ${card.list}` : "Inbox"}, {timeText(new Date(card.archived_at))}{:else}{card.list}{/if}
              </span>
              {#if card.labels.length > 0}<Labels labels={card.labels} />{/if}
            </div>
            {#if card.archived && can(card.board_id, "editor")}
              <IconButton label={`Restore ${card.title}`} variant="ghost" size="sm" onclick={() => restore(`/cards/${card.id}`)}>
                <ArchiveRestore />
              </IconButton>
              {#if can(card.board_id, "admin")}
                <IconButton label={`Delete ${card.title}`} variant="ghost" size="sm" onclick={() => removeForever(confirm, `/cards/${card.id}`, card.title)}>
                  <Trash2 />
                </IconButton>
              {/if}
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/each}
  {#if more}
    <div><Button variant="secondary" size="sm" onclick={() => load(cards.length + 1, cards)}>Show more</Button></div>
  {/if}
{/if}
