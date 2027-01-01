<!-- For administrators of the site: who can use it. -->
<script lang="ts">
  import { Button, DropdownMenu, Heading, IconButton, Section, Select, Stack, Switch, Text, useConfirm } from "@cofob2/design-system-svelte";
  import { Ellipsis } from "@lucide/svelte";
  import { api, ApiError } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import type { Account, SiteSettings, Team } from "../lib/types";
  import InviteForm from "./InviteForm.svelte";
  import Person from "./Person.svelte";

  const confirm = useConfirm();
  let accounts = $state.raw<Account[]>([]);
  let settings = $state.raw<SiteSettings | null>(null);
  let chosen = $state<Record<number, string>>({});

  $effect(() => {
    void store.revision;
    Promise.all([api.get<Account[]>("/accounts"), api.get<SiteSettings>("/settings")]).then(
      (answer) => ([accounts, settings] = answer),
      (error) => {
        if (!(error instanceof ApiError)) throw error;
      },
    );
  });

  const save = (patch: Partial<SiteSettings>) => {
    const next = { ...settings!, ...patch };
    return store.change(() => api.put("/settings", next), () => (settings = next));
  };

  const note = ({ email, admin, disabled, fixed }: Account) =>
    [email, fixed ? "Owner of the site" : admin && "Administrator", disabled && "Disabled"].filter(Boolean).join(", ");

  const actions = ({ admin, disabled }: Account) => [
    { id: "admin", label: admin ? "Take the administration away" : "Make an administrator", disabled },
    { id: "disable", label: disabled ? "Enable" : "Disable", destructive: !disabled },
    ...(disabled ? [{ id: "delete", label: "Delete forever", destructive: true }] : []),
  ];

  async function act(account: Account, action: string) {
    const { id, name, admin, disabled } = account;
    const patch = (body: object) => store.change(() => api.patch(`/accounts/${id}`, body));
    if (action === "admin") return patch({ admin: !admin });
    if (action === "delete") {
      const sure = await confirm({
        title: `Delete ${name} forever?`,
        description: "The Inbox and the own boards of this person are also deleted. Boards of teams stay. This cannot be undone.",
        confirmLabel: "Delete",
        tone: "danger",
      });
      if (sure) await store.change(() => api.delete(`/accounts/${id}`));
      return;
    }
    const sure =
      disabled ||
      (await confirm({
        title: `Disable ${name}?`,
        description: "The person is signed out everywhere at once, also in apps and assistants. Nothing is deleted.",
        confirmLabel: "Disable",
        tone: "danger",
      }));
    if (sure) await patch({ disabled: !disabled });
  }

  const rescue = (team: Team) =>
    store.change(() => api.put(`/teams/${team.id}/members/${chosen[team.id] ?? store.me.user.id}`, { admin: true }));
  const active = $derived(accounts.filter(({ disabled }) => !disabled));
</script>

<Stack gap="lg">
  <Section>
    <Stack gap="sm">
      <Heading level={2} size="md">Invite somebody</Heading>
      <Text>The link makes an account here. The person also needs an account at the sign-in page. To invite people to a team, use the page of the team.</Text>
      <InviteForm />
    </Stack>
  </Section>
  <Section>
    <Stack gap="sm">
      <Heading level={2} size="md">People</Heading>
      <ul class="rows" aria-label="Accounts">
        {#each accounts as account (account.id)}
          <li data-disabled={account.disabled || undefined}>
            <Person person={account} note={note(account)} />
            {#if !account.fixed && account.id !== store.me.user.id}
              <DropdownMenu items={actions(account)} onSelect={({ id }) => void act(account, id)} placement="bottom">
                {#snippet trigger({ open, expanded, controls })}
                  <IconButton label={`Actions for ${account.name}`} variant="ghost" size="sm" aria-haspopup="menu" aria-expanded={expanded} aria-controls={controls} onclick={() => open()}>
                    <Ellipsis />
                  </IconButton>
                {/snippet}
              </DropdownMenu>
            {/if}
          </li>
        {/each}
      </ul>
    </Stack>
  </Section>
  {#if store.lostTeams.length > 0}
    <Section>
      <Stack gap="sm">
        <Heading level={2} size="md">Teams without an administrator</Heading>
        {#each store.lostTeams as team (team.id)}
          <div class="invite">
            <Select
              label={team.name}
              bind:value={() => chosen[team.id] ?? String(store.me.user.id), (value) => (chosen[team.id] = value)}
              options={active.map(({ id, name }) => ({ value: String(id), label: name }))}
            />
            <Button variant="secondary" onclick={() => rescue(team)}>Make an administrator</Button>
          </div>
        {/each}
      </Stack>
    </Section>
  {/if}
  {#if settings}
    <Section>
      <Stack gap="md">
        <Heading level={2} size="md">Rules</Heading>
        <Switch
          label="Only administrators of the site invite new people"
          description="Administrators of teams can then add only people who have an account."
          checked={settings.only_admins_invite}
          onCheckedChange={(only_admins_invite) => save({ only_admins_invite })}
        />
        <Switch
          label="Allow public boards"
          description="Without this, all public links stop to work."
          checked={settings.public_boards}
          onCheckedChange={(public_boards) => save({ public_boards })}
        />
      </Stack>
    </Section>
  {/if}
</Stack>
