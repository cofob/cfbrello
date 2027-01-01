<!-- Who sees a board: the team, single people, and with a link everybody. -->
<script lang="ts">
  import { Alert, Button, CopyButton, Dialog, Heading, IconButton, Inline, Select, Spinner, Stack, Switch, Text, TextField, useConfirm } from "@cofob2/design-system-svelte";
  import { LogOut, X } from "@lucide/svelte";
  import { atLeast, meFirst } from "../lib/access.svelte";
  import { api, ApiError } from "../lib/api";
  import { go } from "../lib/router.svelte";
  import { store } from "../lib/store.svelte";
  import { roles, type Access, type Board, type BoardMember, type PublicAccess, type Role, type Team } from "../lib/types";
  import InviteForm from "./InviteForm.svelte";
  import Person from "./Person.svelte";

  let { board, onClose }: { board: Board; onClose: () => void } = $props();

  const confirm = useConfirm();
  let access = $state.raw<Access | null>(null);
  let handle = $state("");
  let role = $state<string>("editor");
  let target = $state("");
  let teamName = $state("");

  const isAdmin = $derived(atLeast(board.role, "admin"));
  const team = $derived(store.teams.find(({ id }) => id === board.team_id));
  const choices = Object.entries(roles).map(([value, label]) => ({ value, label }));

  async function load() {
    try {
      access = await api.get<Access>(`/boards/${board.id}/access`);
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
    }
  }
  $effect(() => {
    void store.revision;
    void load();
  });

  async function change(request: () => Promise<unknown>) {
    await store.change(request);
    await load();
  }
  const patch = (body: object) => change(() => api.patch(`/boards/${board.id}/access`, body));
  const publish = (changes: Partial<PublicAccess> & { on?: boolean; new_key?: boolean }) => patch({ public: changes });

  async function addPerson(event: Event) {
    event.preventDefault();
    if (!handle.trim()) return;
    const added = await store.change(async () => {
      await api.post(`/boards/${board.id}/members`, { handle, role });
      return true;
    });
    if (added) handle = "";
    await load();
  }

  const setRole = (person: BoardMember, role: string) =>
    change(() => (role === "team" ? api.delete(`/boards/${board.id}/members/${person.id}`) : api.put(`/boards/${board.id}/members/${person.id}`, { role })));

  async function remove(person: BoardMember) {
    const me = person.id === store.me.user.id;
    const sure = await confirm({
      title: me ? `Leave "${board.name}"?` : `Remove ${person.name} from the board?`,
      description: me ? "You need a new invitation to come back." : "Cards of this person lose them as an assignee.",
      confirmLabel: me ? "Leave" : "Remove",
      tone: "danger",
    });
    if (!sure) return;
    await store.change(() => api.delete(`/boards/${board.id}/members/${person.id}`));
    if (!me) return load();
    onClose();
    go("/");
  }

  async function move(event: Event) {
    event.preventDefault();
    await store.change(async () => {
      let id = Number(target);
      if (target === "new") {
        const time_zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
        id = (await api.post<Team>("/teams", { name: teamName, color: board.color, time_zone })).id;
      }
      await api.put(`/boards/${board.id}/team`, { team_id: id });
    });
    await load();
  }

  async function takeBack() {
    const sure = await confirm({
      title: "Make it your own board?",
      description: "Nobody else in the team will see it, and its cards lose their assignees.",
      confirmLabel: "Take it out of the team",
      tone: "danger",
    });
    if (sure) await change(() => api.put(`/boards/${board.id}/team`, { team_id: null }));
  }

  async function renewAddress() {
    const sure = await confirm({ title: "Make a new address?", description: "The old link stops to work for everybody.", confirmLabel: "New address" });
    if (sure) await publish({ new_key: true });
  }

  const url = $derived(access?.public.key ? `${location.origin}/p/${access.public.key}` : "");
</script>

<Dialog open title={`Share "${board.name}"`} size="md" onOpenChange={(open) => !open && onClose()}>
  {#if !access}
    <Spinner label="Loading" />
  {:else}
    <Stack gap="lg">
      {#if board.team_id === null}
        <section>
          <Stack gap="sm">
            <Heading level={3} size="sm">Work together</Heading>
            <Text size="sm" tone="muted">Only you can see this board. Move it to a team to share it. Its labels go with it.</Text>
            <form class="invite" onsubmit={move}>
              <Select
                label="Team"
                placeholder="Choose a team"
                bind:value={target}
                options={[...store.teams.map(({ id, name }) => ({ value: String(id), label: name })), { value: "new", label: "A new team" }]}
              />
              {#if target === "new"}<TextField label="Name of the team" bind:value={teamName} required maxlength={500} />{/if}
              <Button type="submit" disabled={!target || (target === "new" && !teamName.trim())}>Move the board</Button>
            </form>
          </Stack>
        </section>
      {:else}
        <section>
          <Stack gap="sm">
            <Heading level={3} size="sm">People</Heading>
            {#if isAdmin}
              <Select
                label={`Everybody in "${board.team}"`}
                value={access.team_role ?? "none"}
                onchange={(event) => patch({ team_role: event.currentTarget.value })}
                options={[{ value: "none", label: "No access" }, ...choices.filter(({ value }) => value !== "admin")]}
              />
            {/if}
            <ul class="rows" aria-label="People on the board">
              {#each meFirst(access.members) as person (person.id)}
                {const me = $derived(person.id === store.me.user.id)}
                {const teamAdmin = $derived(team?.members.some(({ id, admin }) => id === person.id && admin) ?? false)}
                <li>
                  <Person {person} note={person.guest ? "Guest" : teamAdmin ? "Administrator of the team" : undefined} />
                  {#if isAdmin && !teamAdmin && !me}
                    <Select
                      size="sm"
                      aria-label={`Role of ${person.name}`}
                      value={person.from_team ? "team" : person.role}
                      onchange={(event) => setRole(person, event.currentTarget.value)}
                      options={[...(person.guest ? [] : [{ value: "team", label: `As the team (${roles[access.team_role ?? "viewer"]})` }]), ...choices]}
                    />
                  {:else}<Text size="sm" tone="muted">{roles[person.role]}</Text>{/if}
                  {#if person.guest && (isAdmin || me)}
                    <IconButton label={me ? "Leave the board" : `Remove ${person.name}`} variant="ghost" size="sm" onclick={() => remove(person)}>
                      {#if me}<LogOut />{:else}<X />{/if}
                    </IconButton>
                  {/if}
                </li>
              {/each}
            </ul>
          </Stack>
        </section>
        {#if isAdmin}
          <section>
            <Stack gap="sm">
              <Heading level={3} size="sm">Add a guest</Heading>
              <Text size="sm" tone="muted">A guest sees only this board and not the team. Add somebody with an account, or invite a new person with a link.</Text>
              <form class="invite" onsubmit={addPerson}>
                <TextField label="Somebody with an account" bind:value={handle} placeholder="@name" autocapitalize="none" autocomplete="off" />
                <Select label="Role" bind:value={role} options={choices} />
                <Button type="submit" variant="secondary" disabled={!handle.trim()}>Add</Button>
              </form>
              <InviteForm board={board.id} as={role as Role} />
            </Stack>
          </section>
        {/if}
      {/if}

      <section>
        <Stack gap="sm">
          <Heading level={3} size="sm">Public link</Heading>
          {#if isAdmin}
            <Switch
              label="Everybody with the link can read"
              description="Without an account. Nobody can change anything there."
              disabled={!store.me.public_boards && access.public.key === null}
              checked={access.public.key !== null}
              onCheckedChange={(on) => publish({ on })}
            />
            {#if !store.me.public_boards}<Text size="sm" tone="muted">The administrators of the site do not allow public boards.</Text>{/if}
            {#if url}
              <code class="invite__url">{url}</code>
              <Inline gap="sm">
                <CopyButton value={url} copyLabel="Copy the link" size="sm" />
                <Button href={url} target="_blank" variant="secondary" size="sm">Open</Button>
                <Button variant="ghost" size="sm" onclick={renewAddress}>New address</Button>
              </Inline>
              <fieldset class="switches">
                <legend>Lists, cards, descriptions, and checklists always show. Also show:</legend>
                <Switch label="Attachments" checked={access.public.files} onCheckedChange={(files) => publish({ files })} />
                <Switch label="Comments" checked={access.public.comments} onCheckedChange={(comments) => publish({ comments })} />
                <Switch label="Names of people" checked={access.public.people} onCheckedChange={(people) => publish({ people })} />
                <Switch label="History" checked={access.public.history} onCheckedChange={(history) => publish({ history })} />
              </fieldset>
            {/if}
          {:else if access.public.key !== null}
            <Alert tone="info" title="This board is public">Everybody with the link can read it.</Alert>
          {:else}
            <Text size="sm" tone="muted">The board is not public.</Text>
          {/if}
        </Stack>
      </section>
      {#if board.team_id !== null && team?.admin}
        <div><Button variant="ghost" size="sm" onclick={takeBack}>Take the board out of the team</Button></div>
      {/if}
    </Stack>
  {/if}
  {#snippet footer()}<Button onclick={onClose}>Done</Button>{/snippet}
</Dialog>
