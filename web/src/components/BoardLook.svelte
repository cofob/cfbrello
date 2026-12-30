<!-- The background of a board. Each choice shows at once. -->
<script lang="ts">
  import { Button, IconButton, Popover, Slider, Stack, toast, useConfirm } from "@cofob2/design-system-svelte";
  import { ImagePlus, Palette, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { api, ApiError, uploadImage } from "../lib/api";
  import { backdrop, shrink } from "../lib/backdrop";
  import { transition } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import { styles, type Board, type BoardPatch, type Image } from "../lib/types";
  import ColorPicker from "./ColorPicker.svelte";

  let { board }: { board: Board } = $props();

  const confirm = useConfirm();
  let open = $state(false);
  let images = $state.raw<Image[]>([]);
  let uploading = $state(false);
  let dim = $state(untrack(() => board.dim));
  let picker: HTMLInputElement;

  const names = { soft: "Soft", plain: "Plain", vivid: "Vivid", mesh: "Mesh", dots: "Dots", grid: "Grid", stripes: "Stripes" };

  $effect(() => void (dim = board.dim));
  $effect(() => {
    void store.revision;
    if (!open) return;
    api.get<Image[]>("/backgrounds").then((list) => (images = list)).catch(() => {});
  });

  const change = (patch: BoardPatch) => transition(() => void store.updateBoard(board.id, patch), { kind: "look" });

  async function add(file: File | undefined) {
    if (!file) return;
    uploading = true;
    try {
      const image = await uploadImage(await shrink(file));
      images = [image, ...images];
      await change({ image_id: image.id });
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      toast({ title: error.message, tone: "danger" });
    } finally {
      uploading = false;
    }
  }

  async function remove(image: Image) {
    const sure = await confirm({
      title: "Delete this image?",
      description: "Boards with it show their color again.",
      confirmLabel: "Delete",
      tone: "danger",
    });
    if (sure) await store.change(() => api.delete(`/backgrounds/${image.id}`));
  }
</script>

<Popover label="Background" placement="bottom" bind:open>
  {#snippet trigger({ open, expanded, controls })}
    <IconButton label="Background" variant="ghost" size="sm" tooltip="bottom" aria-haspopup="dialog" aria-expanded={expanded} aria-controls={controls} onclick={() => open()}>
      <Palette />
    </IconButton>
  {/snippet}
  <Stack gap="md">
    <ColorPicker bind:value={() => board.color, (color) => void change({ color })} />
    <fieldset class="choices">
      <legend class="cf-field__label">Style</legend>
      {#each styles as style (style)}
        <button
          type="button"
          class="choice"
          aria-pressed={!board.image_id && board.style === style}
          onclick={() => change({ style })}
        >
          <span class="choice__picture backdrop" {...backdrop({ ...board, style, image_id: null })}></span>{names[style]}
        </button>
      {/each}
    </fieldset>
    <fieldset class="choices">
      <legend class="cf-field__label">Image</legend>
      {#each images as image (image.id)}
        <div class="choice">
          <button type="button" aria-label={image.name} aria-pressed={board.image_id === image.id} onclick={() => change({ image_id: image.id })}>
            <img class="choice__picture" src={`/api/images/${image.id}`} alt="" loading="lazy" />
          </button>
          <IconButton label={`Delete ${image.name}`} variant="secondary" size="xs" onclick={() => remove(image)}><X /></IconButton>
        </div>
      {/each}
      <Button variant="secondary" size="sm" loading={uploading} onclick={() => picker.click()}>
        {#snippet leading()}<ImagePlus aria-hidden="true" />{/snippet}Upload
      </Button>
      <input
        bind:this={picker}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/avif,image/gif"
        hidden
        onchange={(event) => {
          void add(event.currentTarget.files?.[0]);
          event.currentTarget.value = "";
        }}
      />
    </fieldset>
    {#if board.image_id}
      <Slider
        label="Fade the image"
        min={0}
        max={90}
        step={5}
        bind:value={dim}
        showValue
        formatValue={(value) => `${value}%`}
        onValueCommit={(dim) => void store.updateBoard(board.id, { dim })}
      />
    {/if}
  </Stack>
</Popover>
