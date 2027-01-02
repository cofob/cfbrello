<script lang="ts">
  import { Alert, Button, DescriptionList, Heading, Inline, Spinner, Stack, Switch, Text } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import type { Consent } from "../lib/types";

  let { id }: { id: string } = $props();

  let write = $state(true);
  let sent = $state(false);
  // svelte-ignore state_referenced_locally
  const request = api.get<Consent>(`/consent/${id}`);

  async function decide(allow: boolean) {
    sent = true;
    const answer = await store.change(() => api.post<{ redirect: string }>(`/consent/${id}`, { allow, write }));
    if (answer) location.assign(answer.redirect);
    else sent = false;
  }
</script>

<main class="center">
  {#await request}
    <Spinner label="Loading" />
  {:then consent}
    <div class="consent">
      <Stack gap="lg">
        <Heading level={1} size="2xl">Connect {consent.client}?</Heading>
        {#if consent.app}
          <Text>It gets full access to everything that you have in this browser, also to the boards of your teams.</Text>
          <Alert tone="warning" title="It can also delete">
            Continue only if you started the sign-in in your app a moment ago.
          </Alert>
        {:else}
          <Text>It gets access with MCP to all boards, cards, and attachments that you can see, also to those of your teams.</Text>
        {/if}
        <DescriptionList
          items={[
            { term: "Identity", description: consent.verified_host ? `Published by ${consent.verified_host}` : "Not verified. The app chose its name itself." },
            { term: "Sends the answer to", description: consent.redirect_to },
          ]}
        />
        {#if consent.loopback}
          <Alert tone="warning" title="This is a program on your device">
            Continue only if you started the connection yourself a moment ago.
          </Alert>
        {/if}
        {#if consent.write}
          <Switch label="Allow changes" description="It can create, change, and archive. It cannot delete boards, lists, or cards, and cannot change who sees them." bind:checked={write} />
        {/if}
        <Inline gap="sm">
          <Button loading={sent} onclick={() => decide(true)}>Connect</Button>
          <Button variant="secondary" disabled={sent} onclick={() => decide(false)}>Refuse</Button>
        </Inline>
      </Stack>
    </div>
  {:catch error}
    <Alert tone="danger" title="This request is not valid">
      {error instanceof ApiError && error.status === 404 ? "It is too old or it is already answered. Start the connection again." : error.message}
    </Alert>
  {/await}
</main>
