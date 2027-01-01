<script lang="ts">
  import {
    Button,
    CodeBlock,
    CopyButton,
    Heading,
    Inline,
    List,
    Section,
    Stack,
    Tabs,
    Text,
    useConfirm,
  } from "@cofob2/design-system-svelte";
  import Appearance from "../components/Appearance.svelte";
  import Accounts from "../components/Accounts.svelte";
  import GoogleSettings from "../components/GoogleSettings.svelte";
  import LabelEditor from "../components/LabelEditor.svelte";
  import MailSettings from "../components/MailSettings.svelte";
  import { api, ApiError } from "../lib/api";
  import { transition } from "../lib/motion.svelte";
  import { query } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { Connection } from "../lib/types";

  const confirm = useConfirm();
  const order = ["appearance", "labels", "notifications", "connections", "people"];
  // Google sends the owner back to the connections.
  let tab = $state(query().get("tab") ?? "appearance");
  const showTab = (next: string) =>
    void transition(() => (tab = next), { kind: "tab", direction: order.indexOf(next) > order.indexOf(tab) ? 1 : -1 });
  let connections = $state.raw<Connection[]>([]);

  const load = () =>
    api
      .get<Connection[]>("/connections")
      .then((answer) => (connections = answer))
      .catch((error) => {
        if (!(error instanceof ApiError)) throw error;
      });
  $effect(() => {
    void store.revision;
    void load();
  });

  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  const day = (seconds: number) => date.format(new Date(seconds * 1000));

  async function disconnect(connection: Connection) {
    const sure = await confirm({ title: `Disconnect ${connection.client}?`, confirmLabel: "Disconnect", tone: "danger" });
    if (sure) await store.change(() => api.delete(`/connections/${connection.id}`));
    await load();
  }
</script>

<svelte:head><title>Settings · cfbrello</title></svelte:head>

<div class="page page--narrow">
  <header class="page__header">
    <Heading level={1} size="2xl">Settings</Heading>
    <Inline gap="sm">
      <Text size="sm" tone="muted">{store.me.user.name}, @{store.me.user.handle}</Text>
      <Button variant="secondary" size="sm" onclick={() => store.signOut()}>Sign out</Button>
    </Inline>
  </header>
  <Tabs
    label="Settings"
    bind:value={() => tab, showTab}
    tabs={[
      { id: "appearance", label: "Appearance", content: look },
      { id: "labels", label: "Labels", content: labels },
      { id: "notifications", label: "Notifications", content: notifications },
      { id: "connections", label: "Connections", content: apps },
      ...(store.me.user.admin ? [{ id: "people", label: "People", content: people }] : []),
    ]}
  />
</div>

{#snippet look()}<Appearance />{/snippet}

{#snippet labels()}
  <Stack gap="md">
    <Text tone="muted">For your Inbox and your own boards. Each team has its labels on its page.</Text>
    <LabelEditor />
  </Stack>
{/snippet}

{#snippet notifications()}<MailSettings />{/snippet}
{#snippet people()}<Accounts />{/snippet}

{#snippet apps()}
  <Stack gap="lg">
    <Section>
      <Stack gap="sm">
        <Heading level={2} size="md">Connect an assistant</Heading>
        <Text>Add this address as an MCP server, for example as a custom connector in Claude. Then approve it here. It gets your rights, and it cannot invite people or make boards public.</Text>
        <Inline gap="sm"><code>{store.me.mcp_url}</code><CopyButton value={store.me.mcp_url} copyLabel="Copy the address" size="sm" /></Inline>
        <CodeBlock language="sh" code={`claude mcp add --transport http cfbrello ${store.me.mcp_url}`} />
      </Stack>
    </Section>
    {#if connections.length > 0}
      <List
        variant="divided"
        items={connections.map((connection) => ({
          id: String(connection.id),
          title: connection.client,
          description: `${connection.app ? "Full access" : connection.write ? "Reads and changes" : "Only reads"}. Connected ${day(connection.created_at)}${connection.last_used_at ? `, last used ${day(connection.last_used_at)}` : ", never used"}.`,
          trailing: disconnectButton,
        }))}
      />
    {:else}
      <Text tone="muted">Nothing is connected.</Text>
    {/if}
    <GoogleSettings />
  </Stack>
{/snippet}

{#snippet disconnectButton({ id }: { id: string })}
  <Button variant="secondary" size="sm" onclick={() => disconnect(connections.find((connection) => String(connection.id) === id)!)}>
    Disconnect
  </Button>
{/snippet}
