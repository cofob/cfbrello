<script lang="ts">
  import { AttachmentList, Button, Heading, Lightbox, useConfirm } from "@cofob2/design-system-svelte";
  import { slide } from "svelte/transition";
  import { api, fileUrl } from "../lib/api";
  import { ms } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import type { CardDetails } from "../lib/types";
  import { uploads } from "../lib/uploads.svelte";

  let { card, editable }: { card: CardDetails; editable: boolean } = $props();

  const confirm = useConfirm();
  const isImage = (mime: string) => /^image\/(png|jpeg|gif|webp|avif)$/.test(mime);
  const images = $derived(card.files.filter(({ mime }) => isImage(mime)));
  const items = $derived([
    ...uploads.list
      .filter((upload) => upload.card === card.id)
      .map(({ id, file, progress, error }) => ({ id, name: file.name, size: file.size, ...(error ? { error } : { progress }) })),
    ...card.files.map((file) => ({ id: String(file.id), name: file.name, size: file.size, href: fileUrl(file) })),
  ]);

  async function remove(id: string) {
    const file = card.files.find((file) => String(file.id) === id);
    if (!file) return uploads.remove(id);
    const sure = await confirm({ title: `Delete ${file.name}?`, description: "This cannot be undone.", confirmLabel: "Delete", tone: "danger" });
    if (sure) await store.change(() => api.delete(`/attachments/${id}`));
  }
</script>

{#if items.length > 0}
  <section aria-labelledby="files" transition:slide={{ duration: ms(200) }}>
    <Heading level={2} size="sm" id="files">Attachments</Heading>
    {#if images.length > 0}
      <Lightbox>
        <ul class="pictures">
          {#each images as image (image.id)}
            <li>
              <a href={fileUrl(image)}><img src={fileUrl(image)} alt={image.name} loading="lazy" /></a>
              {#if editable}<Button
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
