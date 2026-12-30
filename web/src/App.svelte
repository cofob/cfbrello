<script lang="ts">
  import { Button, EmptyState, Spinner, ThemeProvider, ToastProvider } from "@cofob2/design-system-svelte";
  import { route } from "./lib/router.svelte";
  import { store } from "./lib/store.svelte";
  import { theme } from "./lib/theme.svelte";
  import ConsentPage from "./pages/ConsentPage.svelte";
  import SignInPage from "./pages/SignInPage.svelte";
  import Workspace from "./Workspace.svelte";

  void store.start();
</script>

<ThemeProvider bind:preference={theme.preference}>
  <ToastProvider>
    {#if store.status === "ready"}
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
