<script lang="ts">
  import { IconButton, Popover } from "@cofob2/design-system-svelte";
  import { Bell } from "@lucide/svelte";
  import { store } from "../lib/store.svelte";
  import NotificationList from "./NotificationList.svelte";

  let open = $state(false);
</script>

<Popover label="Notifications" placement="bottom" class="bell" bind:open>
  {#snippet trigger({ open, expanded, controls })}
    <span class="bell__button" data-count={store.me.unread > 0 ? Math.min(store.me.unread, 99) : undefined}>
      <IconButton
        label={store.me.unread > 0 ? `Notifications (${store.me.unread})` : "Notifications"}
        variant="ghost"
        aria-haspopup="dialog"
        aria-expanded={expanded}
        aria-controls={controls}
        onclick={open}><Bell /></IconButton
      >
    </span>
  {/snippet}
  {#if open}<NotificationList onOpen={() => (open = false)} />{/if}
</Popover>
