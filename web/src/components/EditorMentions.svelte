<!-- Cards for a word that starts with `#` in the editor, and people for `@`. The editor itself has no suggestions. -->
<script lang="ts">
  import { createPopoverController, findSuggestionQuery } from "@cofob2/design-system-css";
  import type { RichTextEditorController } from "@cofob2/design-system-editor";
  import type { MessageSuggestion } from "@cofob2/design-system-svelte";
  import { boardPeople } from "../lib/access.svelte";
  import { suggestCards, suggestPeople } from "../lib/mentions.svelte";

  let { editor, card, board }: { editor: RichTextEditorController; card: number; board: number | null } = $props();

  const listId = $props.id();
  let anchor: HTMLSpanElement;
  let popup: HTMLDivElement;
  let items = $state.raw<MessageSuggestion[]>([]);
  let active = $state(0);
  let place = $state.raw({ left: 0, top: 0, height: 0 });
  /** The word whose list is open, was closed, or has no items. */
  let word: string | null = null;
  let request: AbortController | undefined;

  /** The word before the cursor, if it starts with the sign. */
  function find() {
    const { selection } = editor.view.state;
    const { $from: cursor } = selection;
    if (!selection.empty || !cursor.parent.isTextblock || cursor.parent.type.spec.code) return null;
    const text = cursor.parent.textBetween(0, cursor.parentOffset, undefined, " ");
    const found = findSuggestionQuery(text, ["#", "@"]);
    return found && { sign: found.sign, query: found.query, from: cursor.start() + found.start, to: cursor.pos };
  }

  function close() {
    request?.abort();
    items = [];
  }

  async function search() {
    const found = find();
    const next = found && `${found.from} ${found.sign}${found.query}`;
    if (next === word) return;
    word = next;
    request?.abort();
    if (!found) return close();
    const { signal } = (request = new AbortController());
    const wanted = found.sign === "@" ? boardPeople.load(board).then((people) => suggestPeople(found.query, people)) : suggestCards(found.query, signal, card);
    const cards = await wanted.catch(() => []);
    if (signal.aborted) return;
    const { left, top, bottom } = editor.view.coordsAtPos(found.from);
    place = { left, top, height: bottom - top };
    active = 0;
    items = cards;
  }

  function choose(item: MessageSuggestion | undefined) {
    const found = find();
    close();
    if (!item || !found) return;
    const { view } = editor;
    view.dispatch(view.state.tr.insertText(`${item.text} `, found.from, found.to));
    view.focus();
  }

  function press(event: KeyboardEvent) {
    const { key, isComposing, altKey, ctrlKey, metaKey, shiftKey } = event;
    if (items.length === 0 || isComposing || altKey || ctrlKey || metaKey || shiftKey) return;
    if (key === "ArrowDown") active = (active + 1) % items.length;
    else if (key === "ArrowUp") active = (active - 1 + items.length) % items.length;
    else if (key === "Enter" || key === "Tab") choose(items[active]);
    else if (key === "Escape") close();
    else return;
    event.preventDefault();
    // The editor and the card also use these keys.
    event.stopPropagation();
  }

  $effect(() => {
    const field = editor.view.dom;
    const parent = field.parentElement!;
    const listeners = new AbortController();
    const { signal } = listeners;
    // The editor reads the new text first.
    const later = () => setTimeout(() => !signal.aborted && void search());
    for (const type of ["input", "keyup", "click"]) field.addEventListener(type, later, { signal });
    field.addEventListener("blur", () => ((word = null), close()), { signal });
    parent.addEventListener("keydown", press, { signal, capture: true });
    return () => {
      listeners.abort();
      request?.abort();
    };
  });

  const open = $derived(items.length > 0);
  $effect(() => {
    if (!open) return;
    const controller = createPopoverController(popup, {
      triggers: [],
      anchor,
      placement: "bottom",
      returnFocus: false,
      closeOnEscape: false,
      onOpenChange: (open) => !open && close(),
    });
    controller.open();
    return () => {
      controller.close();
      controller.destroy();
    };
  });
  $effect(() => {
    const field = editor.view.dom;
    if (!open) return;
    field.setAttribute("aria-controls", listId);
    field.setAttribute("aria-activedescendant", `${listId}-${active}`);
    popup.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
    return () => {
      field.removeAttribute("aria-controls");
      field.removeAttribute("aria-activedescendant");
    };
  });
</script>

<svelte:window
  onscrollcapture={(event) => {
    if (open && !popup.contains(event.target as Node)) close();
  }}
/>

<span
  bind:this={anchor}
  class="editor-mentions__anchor"
  style:left={`${place.left}px`}
  style:top={`${place.top}px`}
  style:height={`${place.height}px`}
></span>
<div bind:this={popup} class="cf-menu editor-mentions" popover="manual">
  <ul id={listId} class="cf-listbox" role="listbox" aria-label="Suggestions">
    {#each items as item, index (item.id)}
      <!-- The keys work in the editor, which keeps the focus. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        id={`${listId}-${index}`}
        role="option"
        class="cf-listbox__option"
        data-index={index}
        aria-selected={index === active}
        onmousedown={(event) => event.preventDefault()}
        onclick={() => choose(item)}
      >
        <span class="cf-listbox__content">
          <span class="cf-listbox__label">{item.label}</span>
          <span class="cf-listbox__description">{item.description}</span>
        </span>
      </li>
    {/each}
  </ul>
</div>
<span class="cf-visually-hidden" aria-live="polite">{open ? `${items.length} suggestions` : ""}</span>
