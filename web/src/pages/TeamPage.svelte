<script lang="ts">
  import { Button, EmptyState, Heading, IconButton, Inline, Link, Select, Stack, Text, TextField, useConfirm } from "@cofob2/design-system-svelte";
  import { LogOut, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import ColorPicker from "../components/ColorPicker.svelte";
  import InviteForm from "../components/InviteForm.svelte";
  import LabelEditor from "../components/LabelEditor.svelte";
  import Person from "../components/Person.svelte";
  import { meFirst } from "../lib/access.svelte";
  import { api } from "../lib/api";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import type { Color, Member, Team } from "../lib/types";

  let { id }: { id: number } = $props();

  const confirm = useConfirm();
  const team = $derived(store.teams.find((team) => team.id === id));
  const boards = $derived(store.boards.filter((board) => board.team_id === id));
  let handle = $state("");
  let name = $state(untrack(() => store.teams.find((team) => team.id === id)?.name ?? ""));
  const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  const zones = Intl.supportedValuesOf("timeZone");

  const patch = (body: Partial<Pick<Team, "name" | "color" | "time_zone" | "week_start">>) => store.change(() => api.patch(`/teams/${id}`, body));

  async function add(event: Event) {
    event.preventDefault();
    const added = await store.change(async () => {
      await api.post(`/teams/${id}/members`, { handle });
      return true;
    });
    if (added) handle = "";
  }

  const setAdmin = (member: Member, admin: boolean) => store.change(() => api.put(`/teams/${id}/members/${member.id}`, { admin }));

  async function remove(member: Member) {
    const me = member.id === store.me.user.id;
    const sure = await confirm({
      title: me ? `Leave "${team?.name}"?` : `Remove ${member.name} from the team?`,
      description: "The boards of the team go away for this person, and their cards lose them as an assignee.",
      confirmLabel: me ? "Leave" : "Remove",
      tone: "danger",
    });
    if (!sure) return;
    const done = await store.change(async () => {
      await api.delete(`/teams/${id}/members/${member.id}`);
      return true;
    });
    if (me && done) go("/");
  }

  async function removeTeam() {
    const sure = await confirm({ title: `Delete the team "${team?.name}"?`, description: "Its labels are also deleted.", confirmLabel: "Delete", tone: "danger" });
    if (!sure) return;
    const done = await store.change(async () => {
      await api.delete(`/teams/${id}`);
      return true;
    });
    if (done) go("/");
  }
</script>

<svelte:head><title>{team?.name ?? "Team"} · cfbrello</title></svelte:head>

{#if !team}
  <div class="center">
    <EmptyState title="No such team" description="You are not a member, or the team is deleted.">
      {#snippet action()}<Link href="/">All boards</Link>{/snippet}
    </EmptyState>
  </div>
{:else}
  <div class="page page--narrow">
    <header class="page__header"><Heading level={1} size="2xl">{team.name}</Heading></header>
    <Stack gap="xl">
      <section>
        <Stack gap="sm">
          <Heading level={2} size="md">Boards</Heading>
          {#if boards.length === 0}<Text tone="muted">The team has no boards that you can see.</Text>{/if}
          <Inline gap="sm">{#each boards as board (board.id)}<Link href={`/b/${board.id}`}>{board.name}</Link>{/each}</Inline>
        </Stack>
      </section>
      <section>
        <Stack gap="sm">
          <Heading level={2} size="md">Members</Heading>
          <ul class="rows" aria-label="Members">
            {#each meFirst(team.members) as member (member.id)}
              {const me = $derived(member.id === store.me.user.id)}
              <li>
                <Person person={member} />
                {#if team.admin}
                  <Select
                    size="sm"
                    aria-label={`Role of ${member.name}`}
                    value={member.admin ? "admin" : "member"}
                    onchange={(event) => setAdmin(member, event.currentTarget.value === "admin")}
                    options={[{ value: "member", label: "Member" }, { value: "admin", label: "Administrator" }]}
                  />
                {:else}<Text size="sm" tone="muted">{member.admin ? "Administrator" : "Member"}</Text>{/if}
                {#if team.admin || me}
                  <IconButton label={me ? "Leave the team" : `Remove ${member.name}`} variant="ghost" size="sm" onclick={() => remove(member)}>
                    {#if me}<LogOut />{:else}<X />{/if}
                  </IconButton>
                {/if}
              </li>
            {/each}
          </ul>
        </Stack>
      </section>
      {#if team.admin}
        <section>
          <Stack gap="sm">
            <Heading level={2} size="md">Add people</Heading>
            <form class="invite" onsubmit={add}>
              <TextField label="Somebody with an account" bind:value={handle} placeholder="@name" autocapitalize="none" autocomplete="off" />
              <Button type="submit" variant="secondary" disabled={!handle.trim()}>Add</Button>
            </form>
            <InviteForm team={id} />
          </Stack>
        </section>
      {/if}
      <section>
        <Stack gap="sm">
          <Heading level={2} size="md">Labels</Heading>
          <Text size="sm" tone="muted">All boards of the team share them.</Text>
          <LabelEditor team={id} />
        </Stack>
      </section>
      {#if team.admin}
        <section>
          <Stack gap="md">
            <Heading level={2} size="md">Settings</Heading>
            <form
              class="invite"
              onsubmit={(event) => {
                event.preventDefault();
                void patch({ name });
              }}
            >
              <TextField label="Name" bind:value={name} required maxlength={500} />
              <Button type="submit" variant="secondary" disabled={!name.trim() || name.trim() === team.name}>Rename</Button>
            </form>
            <ColorPicker bind:value={() => team.color, (color: Color) => void patch({ color })} />
            <div class="invite">
              <Select
                label="Time zone"
                description="For lists that take cards by their date."
                value={team.time_zone ?? "UTC"}
                onchange={(event) => patch({ time_zone: event.currentTarget.value })}
                options={[...new Set(["UTC", ...(team.time_zone ? [team.time_zone] : []), ...zones])].map((zone) => ({ value: zone, label: zone }))}
              />
              <Select
                label="The week starts on"
                value={String(team.week_start ?? 1)}
                onchange={(event) => patch({ week_start: Number(event.currentTarget.value) })}
                options={days.map((label, day) => ({ value: String(day), label }))}
              />
            </div>
            <div><Button variant="danger" size="sm" onclick={removeTeam}>Delete the team</Button></div>
          </Stack>
        </section>
      {/if}
    </Stack>
  </div>
{/if}
