<script lang="ts">
  import { AttachmentList, Button, Heading, Lightbox, useConfirm } from "@cofob2/design-system-svelte";
  import { slide } from "svelte/transition";
  import { api, fileUrl } from "../lib/api";
  import { ms } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import type { CardDetails } from "../lib/types";
  import { uploads } from "../lib/uploads.svelte";

  /** Without a comment, these are the files of the card itself. */
  let { card, editable, comment = null }: { card: CardDetails; editable: boolean; comment?: number | null } = $props();

  const confirm = useConfirm();
  const isImage = (mime: string) => /^image\/(png|jpeg|gif|webp|avif)$/.test(mime);
  // A saved answer from an older version has no comments for its files.
  const files = $derived(card.files.filter((file) => (file.comment_id ?? null) === comment));
  const images = $derived(files.filter(({ mime }) => isImage(mime)));
  const items = $derived([
    ...uploads.of(card.id, comment),
    ...files.map((file) => ({ id: String(file.id), name: file.name, size: file.size, href: fileUrl(file) })),
  ]);

  async function remove(id: string) {
    const file = files.find((file) => String(file.id) === id);
    if (!file) return uploads.remove(id);
    const sure = await confirm({ title: `Delete ${file.name}?`, description: "This cannot be undone.", confirmLabel: "Delete", tone: "danger" });
    if (sure) await store.change(() => api.delete(`/attachments/${id}`));
  }
</script>

{#if items.length > 0}
  <section class="files" aria-label="Attachments" transition:slide={{ duration: ms(200) }}>
    {#if comment === null}<Heading level={2} size="sm">Attachments</Heading>{/if}
    {#if images.length > 0}
      <Lightbox>
        <ul class="pictures">
          {#each images as image (image.id)}
            <li>
              <a href={fileUrl(image)}><img src={fileUrl(image)} alt={image.name} loading="lazy" /></a>
              {#if editable && comment === null}<Button
                variant="ghost"
                size="sm"
                aria-pressed={card.cover === image.id}
                onclick={() => store.updateCard(card.id, { cover: card.cover === image.id ? 0 : image.id })}
              >
                {card.cover === image.id ? "Remove cover" : "Use as cover"}
              </Button>{/if}
            </li>
          {/each}
        </ul>
      </Lightbox>
    {/if}
    <AttachmentList {items} label="Attachments" {...(editable && { onRemove: remove })} onRetry={(id) => uploads.retry(id)} />
  </section>
{/if}
