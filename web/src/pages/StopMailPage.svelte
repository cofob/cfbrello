<!-- The link in the mails. A button does the work, because some mail programs open all links. -->
<script lang="ts">
  import { Button, Heading, Stack, Text } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";

  let { secret }: { secret: string } = $props();

  let status = $state<"ask" | "done" | "failed">("ask");

  async function stop() {
    try {
      await api.post(`/stop-mail/${secret}`);
      status = "done";
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      status = "failed";
    }
  }
</script>

<svelte:head><title>Mails · cfbrello</title></svelte:head>

<main class="center">
  <Stack gap="md" align="center">
    <Heading level={1} size="2xl">Mails of cfbrello</Heading>
    {#if status === "ask"}
      <Text>You still see all notifications on the site.</Text>
      <Button onclick={stop}>Stop the mails</Button>
    {:else if status === "done"}
      <Text>You get no more mails. You can change this in the settings.</Text>
      <Button href="/settings?tab=notifications" variant="secondary">Settings</Button>
    {:else}
      <Text>This did not work. You can also do it in the settings.</Text>
      <Button href="/settings?tab=notifications" variant="secondary">Settings</Button>
    {/if}
  </Stack>
</main>
