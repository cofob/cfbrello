<script lang="ts">
  import { Button, EmptyState, Spinner, ThemeProvider, ToastProvider } from "@cofob2/design-system-svelte";
  import { route } from "./lib/router.svelte";
  import { store } from "./lib/store.svelte";
  import { theme } from "./lib/theme.svelte";
  import InvitePage from "./pages/InvitePage.svelte";
  import PublicBoardPage from "./pages/PublicBoardPage.svelte";
  import StopMailPage from "./pages/StopMailPage.svelte";
  import ConsentPage from "./pages/ConsentPage.svelte";
  import SignInPage from "./pages/SignInPage.svelte";
  import Workspace from "./Workspace.svelte";

  /** These pages also work without a sign-in. */
  const [, page, secret] = $derived(/^\/(p|invite|stop-mail)\/([\w-]+)$/.exec(route.path) ?? []);
  // A public board is the same for everybody, so it does not ask who is there.
  // svelte-ignore state_referenced_locally
  if (page !== "p" && page !== "stop-mail") void store.start();
</script>

<ThemeProvider bind:preference={theme.preference}>
  <ToastProvider>
    {#if page === "p"}
      <PublicBoardPage key={secret!} />
    {:else if page === "stop-mail"}
      <StopMailPage secret={secret!} />
    {:else if page === "invite"}
      <InvitePage token={secret!} />
    {:else if store.status === "ready"}
      {#if route.path.startsWith("/consent/")}
        <ConsentPage id={route.path.slice("/consent/".length)} />
      {:else}
        <Workspace />
      {/if}
    {:else if store.status === "signed-out"}
      <SignInPage />
    {:else}
      <main class="center">
        {#if store.status === "loading"}
          <Spinner label="Loading" />
        {:else}
          <EmptyState title="No connection" description="The server does not answer.">
            {#snippet action()}<Button onclick={() => store.start()}>Try again</Button>{/snippet}
          </EmptyState>
        {/if}
      </main>
    {/if}
  </ToastProvider>
</ThemeProvider>
