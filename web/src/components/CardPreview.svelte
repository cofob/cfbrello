<!-- A look at a mentioned card, while the pointer or the focus is on its link. -->
<script lang="ts">
  import { createPopoverController } from "@cofob2/design-system-css";
  import { Text } from "@cofob2/design-system-svelte";
  import { ListChecks } from "@lucide/svelte";
  import { api, ApiError } from "../lib/api";
  import { placeOf } from "../lib/mentions.svelte";
  import { cardOf, mentionLinks, route } from "../lib/router.svelte";
  import type { CardDetails } from "../lib/types";
  import CardText from "./CardText.svelte";
  import DueBadge from "./DueBadge.svelte";
  import Labels from "./Labels.svelte";

  let surface: HTMLDivElement;
  let shown = $state.raw<{ link: HTMLAnchorElement; card: CardDetails } | null>(null);
  /** The link whose preview is open or comes soon. */
  let current: HTMLAnchorElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function mentionAt(target: EventTarget | null) {
    const link = target instanceof Element ? target.closest<HTMLAnchorElement>("a[href]") : null;
    if (!link?.closest(mentionLinks) || link.origin !== location.origin || link.target) return null;
    return cardOf(link.search) === null ? null : link;
  }

  function open(link: HTMLAnchorElement) {
    clearTimeout(timer);
    if (link === current) return;
    current = link;
    timer = setTimeout(() => void load(link), 300);
  }

  async function load(link: HTMLAnchorElement) {
    try {
      const card = await api.get<CardDetails>(`/cards/${cardOf(link.search)}`);
      if (link === current && link.isConnected) shown = { link, card };
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      if (link === current) current = null;
    }
  }

  function close() {
    clearTimeout(timer);
    current = null;
    shown = null;
  }

  /** The pointer has some time to go from the link to the preview. */
  function closeSoon() {
    clearTimeout(timer);
    if (current) timer = setTimeout(close, 200);
  }

  function hover(event: PointerEvent) {
    if (event.pointerType !== "mouse") return;
    const link = mentionAt(event.target);
    if (link) open(link);
    else if (surface.contains(event.target as Node)) clearTimeout(timer);
    else if (!current?.matches(":focus-visible")) closeSoon();
  }

  function focus(event: FocusEvent) {
    const link = mentionAt(event.target);
    if (link?.matches(":focus-visible")) open(link);
  }

  $effect(() => {
    void route.path;
    void route.query;
    close();
  });
  $effect(() => {
    if (!shown) return;
    const controller = createPopoverController(surface, {
      triggers: [],
      anchor: shown.link,
      placement: "bottom",
      returnFocus: false,
      onOpenChange: (open) => !open && close(),
    });
    controller.open();
    return () => {
      controller.close();
      controller.destroy();
    };
  });
</script>

<svelte:document
  onpointerover={hover}
  onpointerleave={closeSoon}
  onfocusin={focus}
  onfocusout={(event) => event.target === current && closeSoon()}
/>
<svelte:window
  onscrollcapture={(event) => {
    if (shown && !surface.contains(event.target as Node)) close();
  }}
/>

<div bind:this={surface} class="cf-popover card-preview" popover="manual" role="group" aria-label="Preview of the card">
  {#if shown}
    {const { card } = $derived(shown)}
    <Text size="sm" tone="muted">#{card.id}, {placeOf(card)}{card.archived_at ? ", archived" : ""}</Text>
    {#if card.labels.length > 0}<Labels labels={card.labels} />{/if}
    <strong data-done={card.done || undefined}>{card.title}</strong>
    {#if card.due || card.checklist_total}
      <div class="tile__facts">
        {#if card.due}<DueBadge due={card.due} done={card.done} />{/if}
        {#if card.checklist_total}
          <span title="Checklist" data-complete={card.checklist_done === card.checklist_total || undefined}>
            <ListChecks aria-label="Checklist" />{card.checklist_done}/{card.checklist_total}
          </span>
        {/if}
      </div>
    {/if}
    {#if card.description}<div class="card-preview__text" inert><CardText source={card.description} /></div>{/if}
  {/if}
</div>
