<script lang="ts">
  import { Button, EmptyState, Inline, RelativeTime, Spinner } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";
  import { addressOf, markRead, sentence } from "../lib/notifications";
  import { store } from "../lib/store.svelte";
  import type { Notification, Notifications } from "../lib/types";

  let { onOpen }: { onOpen?: () => void } = $props();

  let items = $state.raw<Notification[] | null>(null);
  let more = $state(false);

  async function load(before?: number) {
    try {
      const page = await api.get<Notifications>(`/notifications${before ? `?before=${before}` : ""}`);
      items = before ? [...(items ?? []), ...page.notifications] : page.notifications;
      more = page.more;
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      items ??= [];
    }
  }
  $effect(() => {
    void store.revision;
    void load();
  });

  function open(notification: Notification) {
    if (!notification.read) void markRead({ ids: [notification.id] });
    onOpen?.();
  }
</script>

{#if !items}
  <div class="archive__wait"><Spinner label="Loading" /></div>
{:else if items.length === 0}
  <EmptyState title="No notifications" description="You hear about cards that people give you, mentions, and comments." />
{:else}
  <ul class="notices">
    {#each items as notification (notification.id)}
      <li data-unread={!notification.read || undefined}>
        <a href={addressOf(notification)} onclick={() => open(notification)}>
          <span>{sentence(notification)}</span>
          {#if notification.text}<span class="notices__text">{notification.text}</span>{/if}
          <small>{notification.board ? `${notification.board}, ` : ""}<RelativeTime value={notification.created_at} /></small>
        </a>
      </li>
    {/each}
  </ul>
  <Inline gap="sm">
    {#if store.me.unread > 0}<Button variant="ghost" size="sm" onclick={() => markRead({})}>Mark all as read</Button>{/if}
    {#if more}<Button variant="ghost" size="sm" onclick={() => load(items?.at(-1)?.id)}>Show more</Button>{/if}
  </Inline>
{/if}
