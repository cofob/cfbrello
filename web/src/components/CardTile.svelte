<script lang="ts">
  import { boardKeyShortcuts } from "@cofob2/design-system-css";
  import { CalendarClock, ListChecks, MessageSquare, Paperclip, TextAlignStart } from "@lucide/svelte";
  import { cardUrl } from "../lib/router.svelte";
  import type { Card } from "../lib/types";
  import DoneButton from "./DoneButton.svelte";
  import DueBadge from "./DueBadge.svelte";
  import Labels from "./Labels.svelte";

  let { card, movable = true }: { card: Card; movable?: boolean } = $props();
</script>

<div class="cf-board__content tile" data-done={card.done || undefined}>
  {#if card.cover}
    <img class="tile__cover" src={`/api/attachments/${card.cover}/cover`} alt="" loading="lazy" draggable="false" />
  {/if}
  {#if card.labels.length > 0}<Labels labels={card.labels} />{/if}
  <div class="tile__title">
    <DoneButton {card} />
    <span><a class="cf-board__link" href={cardUrl(card.id)} draggable="false">{card.title}</a></span>
    <small class="tile__id">#{card.id}</small>
  </div>
  {#if card.due || card.has_description || card.checklist_total || card.comments || card.attachments}
    <div class="tile__facts">
      {#if card.due}<DueBadge due={card.due} done={card.done} icon={CalendarClock} />{/if}
      {#if card.has_description}<span title="Description"><TextAlignStart aria-label="Has a description" /></span>{/if}
      {#if card.checklist_total}
        <span title="Checklist" data-complete={card.checklist_done === card.checklist_total || undefined}>
          <ListChecks aria-label="Checklist" />{card.checklist_done}/{card.checklist_total}
        </span>
      {/if}
      {#if card.comments}<span title="Comments"><MessageSquare aria-label="Comments" />{card.comments}</span>{/if}
      {#if card.attachments}<span title="Attachments"><Paperclip aria-label="Attachments" />{card.attachments}</span>{/if}
    </div>
  {/if}
</div>
{#if movable}
  <button
    type="button"
    class="cf-board__move"
    aria-label={`Move ${card.title}`}
    aria-haspopup="menu"
    aria-keyshortcuts={boardKeyShortcuts}
  ></button>
{/if}
