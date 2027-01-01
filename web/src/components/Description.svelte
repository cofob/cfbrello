<script lang="ts">
  import { Button, Spinner } from "@cofob2/design-system-svelte";
  import type { RichTextEditorController } from "@cofob2/design-system-editor";
  import { onDestroy, untrack } from "svelte";
  import { fileUrl } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import type { CardDetails } from "../lib/types";
  import { uploads } from "../lib/uploads.svelte";
  import CardText from "./CardText.svelte";
  import EditorMentions from "./EditorMentions.svelte";

  let { card, editable }: { card: CardDetails; editable: boolean } = $props();

  let editing = $state(false);
  let controller = $state.raw<RichTextEditorController>();
  let text = $state(untrack(() => card.description));
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    if (!editing) text = card.description;
  });

  function save() {
    clearTimeout(timer);
    timer = undefined;
    if (text !== card.description) void store.updateCard(card.id, { description: text });
  }

  function change(value: string) {
    text = value;
    clearTimeout(timer);
    timer = setTimeout(save, 800);
  }

  function edit(event: MouseEvent) {
    // A link in the text opens, and selected text can be copied.
    if (!editable || (event.target as Element).closest("a, button, input") || getSelection()?.toString()) return;
    editing = true;
  }

  function finish() {
    save();
    editing = false;
  }

  onDestroy(() => timer && save());

  /** The editor is large, so it loads only when it is necessary. */
  const editor = () => import("@cofob2/design-system-editor/svelte");
</script>

{#if editing}
  {#await editor()}
    <Spinner label="Loading the editor" />
  {:then { RichTextEditor }}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="description-editor"
      onkeydown={(event) => {
        if (event.key !== "Escape" && !(event.key === "Enter" && (event.metaKey || event.ctrlKey))) return;
        event.preventDefault();
        finish();
      }}
    >
      <RichTextEditor
        aria-labelledby="description"
        label=""
        size="sm"
        minHeight="8rem"
        placeholder="Notes, links, code, tables, # for cards, @ for people"
        value={text}
        bind:editor={controller}
        onValueChange={change}
        onReady={(controller) => controller.focus()}
        onImageUpload={async (file) => {
          const attachment = await uploads.send(card.id, file);
          return { src: fileUrl(attachment), alt: attachment.name };
        }}
      />
      {#if controller}<EditorMentions editor={controller} card={card.id} board={card.board_id} />{/if}
      <Button size="sm" onclick={finish}>Done</Button>
    </div>
  {/await}
{:else if card.description}
  <!-- The button below does the same for the keyboard. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="description" data-editable={editable || undefined} onclick={edit}>
    <CardText source={card.description} />
  </div>
  {#if editable}<Button variant="ghost" size="sm" onclick={() => (editing = true)}>Edit description</Button>{/if}
{:else}
  <button type="button" class="add-button add-button--frame" onclick={() => (editing = true)}>Add a description</button>
{/if}
