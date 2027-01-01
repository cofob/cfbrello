<script lang="ts">
  import { Heading } from "@cofob2/design-system-svelte";
  import NotificationList from "../components/NotificationList.svelte";
</script>

<svelte:head><title>Notifications · cfbrello</title></svelte:head>

<div class="page page--narrow">
  <header class="page__header"><Heading level={1} size="2xl">Notifications</Heading></header>
  <NotificationList />
</div>
