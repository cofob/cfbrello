<!-- Where the link of an invitation leads. Also for people without an account. -->
<script lang="ts">
  import { Alert, BlueLine, Button, Heading, Spinner, Stack, Text } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { Role } from "../lib/types";

  let { token }: { token: string } = $props();

  interface Open {
    by: string;
    team: string | null;
    board: string | null;
    role: Role;
  }
  // svelte-ignore state_referenced_locally
  const request = api.post<Open>("/open-invitation", { token });
  const signIn = $derived(`/auth/login?invitation=${encodeURIComponent(token)}&return_to=/`);
  let sent = $state(false);

  async function accept() {
    sent = true;
    const place = await store.change(() => api.post<{ team_id: number | null; board_id: number | null }>("/invitations/accept", { token }));
    sent = false;
    if (!place) return;
    await store.refresh();
    go(place.board_id ? `/b/${place.board_id}` : place.team_id ? `/team/${place.team_id}` : "/", true);
  }
</script>

<svelte:head><title>Invitation · cfbrello</title></svelte:head>

<main class="center">
  {#await request}
    <Spinner label="Loading" />
  {:then { by, team, board }}
    <div class="consent">
      <Stack gap="lg">
        <Heading level={1} size="2xl"><BlueLine>cfbrello</BlueLine></Heading>
        <Text>
          <strong>{by}</strong> invites you to
          {#if team}the team <strong>{team}</strong>.{:else if board}the board <strong>{board}</strong>.{:else}this kanban board.{/if}
        </Text>
        {#if store.status === "ready"}
          <Text tone="muted">You are signed in as {store.me.user.name}.</Text>
          {#if team || board}<div><Button loading={sent} onclick={accept}>Join</Button></div>
          {:else}<div><Button href="/">You have an account already</Button></div>{/if}
        {:else if store.status === "loading"}
          <Spinner label="Loading" />
        {:else}
          <Text tone="muted">Sign in to join. If you have no account at the sign-in page, ask {by} for one.</Text>
          <div><Button href={signIn}>Sign in and join</Button></div>
        {/if}
      </Stack>
    </div>
  {:catch error}
    <Alert tone="danger" title="This invitation does not work">
      {error instanceof ApiError && error.status === 404 ? "Somebody used it already, or it is too old. Ask for a new one." : error.message}
    </Alert>
  {/await}
</main>
