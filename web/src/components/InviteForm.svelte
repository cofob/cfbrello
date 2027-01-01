<!-- Makes a link to a team, a board, or the site. The link always shows here, so it works without a mail. -->
<script lang="ts">
  import { Alert, Button, CopyButton, IconButton, Inline, Select, Stack, Text, TextField } from "@cofob2/design-system-svelte";
  import { Share2, Trash2 } from "@lucide/svelte";
  import { api, ApiError } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import { roles, type Invitation, type Invited, type Role } from "../lib/types";

  /** With `as`, the form around this one asks for the role. */
  let { team, board, as }: { team?: number; board?: number; as?: Role } = $props();

  let email = $state("");
  let role = $state<string>("editor");
  let sending = $state(false);
  let made = $state.raw<Invited | null>(null);
  let waiting = $state.raw<Invitation[]>([]);

  const choices = $derived(
    board
      ? Object.entries(roles).map(([value, label]) => ({ value, label }))
      : [{ value: "editor", label: "Member" }, { value: "admin", label: "Administrator" }],
  );
  const place = $derived(team ? `?team=${team}` : board ? `?board=${board}` : "");

  $effect(() => {
    void store.revision;
    const path = `/invitations${place}`;
    api.get<Invitation[]>(path).then((answer) => (waiting = answer), (error) => {
      if (!(error instanceof ApiError)) throw error;
      waiting = [];
    });
  });

  async function invite(event: Event) {
    event.preventDefault();
    sending = true;
    const body = { team_id: team ?? null, board_id: board ?? null, role: as ?? role, email: email.trim() || null };
    const answer = await store.change(() => api.post<Invited>("/invitations", body));
    sending = false;
    if (!answer) return;
    made = answer;
    email = "";
  }

  async function renew(invitation: Invitation) {
    made = (await store.change(() => api.post<Invited>(`/invitations/${invitation.id}/link`))) ?? made;
  }

  async function remove(invitation: Invitation) {
    await store.change(() => api.delete(`/invitations/${invitation.id}`));
    if (made?.id === invitation.id) made = null;
  }

  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  const roleName = (role: Role) => choices.find(({ value }) => value === role)?.label ?? "Member";
</script>

<Stack gap="md">
  <form class="invite" onsubmit={invite}>
    {#if store.me.mail}<TextField type="email" label="Email (not required)" bind:value={email} placeholder="anna@example.com" />{/if}
    {#if (team || board) && !as}<Select label="Role" bind:value={role} options={choices} />{/if}
    <Button type="submit" variant={as ? "secondary" : "primary"} loading={sending}>{email.trim() ? "Send an invitation" : "Make a link"}</Button>
  </form>
  {#if made}
    <Alert tone="success" title={made.mailed ? `The mail to ${made.email} is on its way` : made.email ? "The mail did not go out, but the link works" : "Send this link"}>
      <Stack gap="sm">
        <code class="invite__url">{made.url}</code>
        <Inline gap="sm">
          <CopyButton value={made.url} copyLabel="Copy the link" size="sm" />
          {#if "share" in navigator}
            <Button variant="secondary" size="sm" onclick={() => navigator.share({ url: made!.url }).catch(() => {})}>
              {#snippet leading()}<Share2 aria-hidden="true" />{/snippet}Share
            </Button>
          {/if}
        </Inline>
        <Text size="sm">It works one time, for 7 days. You see it only now.</Text>
      </Stack>
    </Alert>
  {/if}
  {#if waiting.length > 0}
    <ul class="rows" aria-label="Open invitations">
      {#each waiting as invitation (invitation.id)}
        <li>
          <div class="rows__text">
            <span>{invitation.email ?? "A link"}</span>
            <small>{team || board ? `${roleName(invitation.role)}, ` : ""}from {invitation.by}, until {date.format(new Date(invitation.expires_at * 1000))}</small>
          </div>
          <Button variant="ghost" size="sm" onclick={() => renew(invitation)}>New link</Button>
          <IconButton label="Delete the invitation" variant="ghost" size="sm" onclick={() => remove(invitation)}><Trash2 /></IconButton>
        </li>
      {/each}
    </ul>
  {/if}
</Stack>
