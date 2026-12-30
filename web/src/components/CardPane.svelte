<script lang="ts">
  import { Button, CopyButton, Heading, IconButton, Stack, toast, useConfirm } from "@cofob2/design-system-svelte";
  import { Archive, ArchiveRestore, ListPlus, Paperclip, Trash2, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { placeOf } from "../lib/mentions.svelte";
  import { cardUrl, closeCard } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { CardDetails } from "../lib/types";
  import { uploads } from "../lib/uploads.svelte";
  import Checklist from "./Checklist.svelte";
  import Description from "./Description.svelte";
  import Discussion from "./Discussion.svelte";
  import DoneButton from "./DoneButton.svelte";
  import DuePicker from "./DuePicker.svelte";
  import Files from "./Files.svelte";
  import LabelPicker from "./LabelPicker.svelte";
  import MoveField from "./MoveField.svelte";

  let { card }: { card: CardDetails } = $props();

  const confirm = useConfirm();
  let title = $state(untrack(() => card.title));
  let editing = $state(false);
  let dropping = $state(false);
  let picker: HTMLInputElement;

  $effect(() => {
    if (!editing) title = card.title;
  });

  function saveTitle() {
    editing = false;
    const next = title.replaceAll(/\s+/gu, " ").trim();
    if (next && next !== card.title) void store.updateCard(card.id, { title: next });
    else title = card.title;
  }

  const attach = (files: Iterable<File>) => uploads.add(card.id, files);

  function paste(event: ClipboardEvent) {
    const files = event.clipboardData?.files;
    // The editor of the description takes its own pictures.
    if (!files?.length || (event.target as Element).closest(".cf-rich-text-editor")) return;
    event.preventDefault();
    attach(files);
  }

  function drop(event: DragEvent) {
    dropping = false;
    if (!event.dataTransfer?.files.length || event.defaultPrevented) return;
    event.preventDefault();
    attach(event.dataTransfer.files);
  }

  function addChecklist() {
    const name = card.checklists.length === 0 ? "Checklist" : `Checklist ${card.checklists.length + 1}`;
    void store.change(() => api.post(`/cards/${card.id}/checklists`, { name, items: [] }));
  }

  async function remove() {
    const sure = await confirm({
      title: "Delete the card forever?",
      description: "Its comments and attachments are also deleted. This cannot be undone.",
      confirmLabel: "Delete",
      tone: "danger",
    });
    if (!sure) return;
    await store.change(() => api.delete(`/cards/${card.id}`));
    closeCard();
  }

  async function archive() {
    await store.archiveCard(card);
    closeCard();
  }

  async function restore() {
    await store.updateCard(card.id, { archived: false });
    toast({ title: `The card is in "${card.list}" again`, tone: "success" });
  }
</script>

<svelte:document onpaste={paste} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="card-pane__surface"
  data-dropping={dropping || undefined}
  ondragover={(event) => {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    dropping = true;
  }}
  ondragleave={(event) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) dropping = false;
  }}
  ondrop={drop}
>
  <header class="card-pane__bar">
    <MoveField {card} />
    <CopyButton value={`#${card.id}`} copyLabel={`#${card.id}`} aria-label={`Copy #${card.id}`} title="Copy the ID" variant="ghost" size="sm" />
    {#if card.archived}
      <IconButton label="Restore" variant="ghost" size="sm" tooltip="bottom" onclick={restore}><ArchiveRestore /></IconButton>
      <IconButton label="Delete" variant="ghost" size="sm" tone="danger" tooltip="bottom" onclick={remove}><Trash2 /></IconButton>
    {:else}
      <IconButton label="Archive" variant="ghost" size="sm" tooltip="bottom" onclick={archive}><Archive /></IconButton>
    {/if}
    <IconButton label="Close" variant="ghost" size="sm" onclick={closeCard}><X /></IconButton>
  </header>

  <div class="card-pane__body">
    <Stack gap="lg">
      <div class="card-pane__title" data-done={card.done || undefined}>
        <DoneButton {card} />
        <textarea
          rows="1"
          aria-label="Title"
          maxlength="500"
          enterkeyhint="done"
          readonly={card.event_url != null}
          bind:value={title}
          onfocus={() => (editing = true)}
          onblur={saveTitle}
          onkeydown={(event) => {
            if (event.key === "Enter") event.preventDefault();
            if (event.key === "Escape") {
              event.preventDefault();
              title = card.title;
            }
            if (event.key === "Enter" || event.key === "Escape") event.currentTarget.blur();
          }}
        ></textarea>
      </div>

      <div class="card-pane__tools">
        <LabelPicker {card} />
        <DuePicker {card} />
        <Button variant="secondary" size="sm" onclick={addChecklist}>
          {#snippet leading()}<ListPlus aria-hidden="true" />{/snippet}Checklist
        </Button>
        <Button variant="secondary" size="sm" onclick={() => picker.click()}>
          {#snippet leading()}<Paperclip aria-hidden="true" />{/snippet}Attach
        </Button>
        <input
          bind:this={picker}
          type="file"
          multiple
          hidden
          onchange={(event) => {
            attach([...(event.currentTarget.files ?? [])]);
            event.currentTarget.value = "";
          }}
        />
      </div>

      <section aria-labelledby="description">
        <Heading level={2} size="sm" id="description">Description</Heading>
        <Description {card} />
      </section>

      {#each card.checklists as checklist (checklist.id)}<Checklist card={card.id} {checklist} />{/each}
      <Files {card} />
      <!-- A saved answer from an older version does not have the list. -->
      {#if card.mentioned_in?.length}
        <section aria-labelledby="mentions">
          <Heading level={2} size="sm" id="mentions">Mentioned in</Heading>
          <ul class="mentions">
            {#each card.mentioned_in as other (other.id)}
              <li>
                <a class="cf-link" href={cardUrl(other.id)} data-done={other.done || undefined}>{other.title}</a>
                <span>#{other.id}, {placeOf(other)}{other.archived_at ? ", archived" : ""}</span>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
      <Discussion {card} />
    </Stack>
  </div>
</div>
