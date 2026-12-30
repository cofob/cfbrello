<script lang="ts">
  import {
    Button,
    CodeBlock,
    CopyButton,
    EmptyState,
    Heading,
    IconButton,
    Inline,
    List,
    Section,
    Stack,
    Tabs,
    Text,
    TextField,
    useConfirm,
  } from "@cofob2/design-system-svelte";
  import { Trash2 } from "@lucide/svelte";
  import Appearance from "../components/Appearance.svelte";
  import ColorPicker from "../components/ColorPicker.svelte";
  import GoogleSettings from "../components/GoogleSettings.svelte";
  import { api, ApiError } from "../lib/api";
  import { transition } from "../lib/motion.svelte";
  import { query } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { Archive, Color, Connection, Label } from "../lib/types";

  const confirm = useConfirm();
  const order = ["appearance", "labels", "connections", "archive"];
  // Google sends the owner back to the connections.
  let tab = $state(query().get("tab") ?? "appearance");
  const showTab = (next: string) =>
    void transition(() => (tab = next), { kind: "tab", direction: order.indexOf(next) > order.indexOf(tab) ? 1 : -1 });
  let archive = $state.raw<Archive>({ boards: [], lists: [], cards: [] });
  let connections = $state.raw<Connection[]>([]);
  let editing = $state<{ id: number | null; name: string; color: Color } | null>(null);

  const load = () =>
    Promise.all([api.get<Archive>("/archive"), api.get<Connection[]>("/connections")])
      .then((answers) => ([archive, connections] = answers))
      .catch((error) => {
        if (!(error instanceof ApiError)) throw error;
      });
  $effect(() => {
    void store.revision;
    void load();
  });

  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  const day = (seconds: number) => date.format(new Date(seconds * 1000));

  const archived = $derived([
    ...archive.boards.map(({ id, name }) => ({ id: `boards/${id}`, title: name, description: "Board" })),
    ...archive.lists.map(({ id, name, board_id }) => ({
      id: `lists/${id}`,
      title: name,
      description: `List of ${store.boards.find((board) => board.id === board_id)?.name ?? "an archived board"}`,
    })),
    ...archive.cards.map(({ id, title, list, board }) => ({
      id: `cards/${id}`,
      title,
      description: `Card in ${board ? `${board} / ${list}` : "Inbox"}`,
    })),
  ]);

  async function remove(path: string, name: string) {
    const sure = await confirm({
      title: `Delete "${name}" forever?`,
      description: "All cards, comments, and attachments in it are also deleted. This cannot be undone.",
      confirmLabel: "Delete",
      tone: "danger",
    });
    if (sure) await store.change(() => api.delete(path));
  }

  async function saveLabel(event: Event) {
    event.preventDefault();
    if (!editing?.name.trim()) return;
    const { id, ...body } = editing;
    const saved = await store.change(() => (id ? api.put<Label>(`/labels/${id}`, body) : api.post<Label>("/labels", body)));
    if (saved) editing = null;
  }

  async function removeLabel(label: Label) {
    const sure = await confirm({
      title: `Delete the label "${label.name}"?`,
      description: "It goes away from all cards.",
      confirmLabel: "Delete",
      tone: "danger",
    });
    if (sure) await store.change(() => api.delete(`/labels/${label.id}`));
  }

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
      <Button variant="secondary" size="sm" onclick={() => store.signOut()}>Sign out</Button>
    </Inline>
  </header>
  <Tabs
    label="Settings"
    bind:value={() => tab, showTab}
    tabs={[
      { id: "appearance", label: "Appearance", content: look },
      { id: "labels", label: "Labels", content: labels },
      { id: "connections", label: "Connections", content: apps },
      { id: "archive", label: "Archive", content: old },
    ]}
  />
</div>

{#snippet look()}<Appearance />{/snippet}

{#snippet labels()}
  <Stack gap="md">
    <ul class="label-list">
      {#each store.labels as label (label.id)}
        <li>
          <span class="label" data-tone={label.color}>{label.name}</span>
          <Button variant="ghost" size="sm" onclick={() => (editing = { ...label })}>Edit</Button>
          <IconButton label={`Delete ${label.name}`} variant="ghost" size="sm" onclick={() => removeLabel(label)}><Trash2 /></IconButton>
        </li>
      {/each}
    </ul>
    {#if editing}
      <form onsubmit={saveLabel}>
        <Stack gap="sm">
          <TextField label="Name" bind:value={editing.name} required maxlength={100} />
          <ColorPicker bind:value={editing.color} />
          <Inline gap="sm">
            <Button type="submit" size="sm">Save</Button>
            <Button variant="ghost" size="sm" onclick={() => (editing = null)}>Cancel</Button>
          </Inline>
        </Stack>
      </form>
    {:else}
      <div><Button variant="secondary" size="sm" onclick={() => (editing = { id: null, name: "", color: "blue" })}>New label</Button></div>
    {/if}
  </Stack>
{/snippet}

{#snippet apps()}
  <Stack gap="lg">
    <Section>
      <Stack gap="sm">
        <Heading level={2} size="md">Connect an assistant</Heading>
        <Text>Add this address as an MCP server, for example as a custom connector in Claude. Then approve it here.</Text>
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

{#snippet old()}
  {#if archived.length > 0}
    <List variant="divided" items={archived.map((item) => ({ ...item, trailing: archivedActions }))} />
  {:else}
    <EmptyState title="The archive is empty" />
  {/if}
{/snippet}

{#snippet archivedActions({ id, title }: { id: string; title: unknown })}
  <Inline gap="xs">
    <Button variant="secondary" size="sm" onclick={() => store.change(() => api.patch(`/${id}`, { archived: false }))}>Restore</Button>
    <IconButton label={`Delete ${title}`} variant="ghost" size="sm" onclick={() => remove(`/${id}`, String(title))}><Trash2 /></IconButton>
  </Inline>
{/snippet}
