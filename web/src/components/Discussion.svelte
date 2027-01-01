<script lang="ts">
  import {
    Button,
    AttachmentList,
    Disclosure,
    Heading,
    IconButton,
    MessageComposer,
    RelativeTime,
    Text,
    Timeline,
    useConfirm,
  } from "@cofob2/design-system-svelte";
  import { Paperclip } from "@lucide/svelte";
  import { slide } from "svelte/transition";
  import { api } from "../lib/api";
  import { atLeast, boardPeople, nameOf } from "../lib/access.svelte";
  import { describe } from "../lib/history";
  import { timeText } from "../lib/dates";
  import { suggestCards, suggestPeople } from "../lib/mentions.svelte";
  import { ms, shift } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import type { CardDetails, Comment, Role } from "../lib/types";
  import { uploads } from "../lib/uploads.svelte";
  import CardText from "./CardText.svelte";
  import Files from "./Files.svelte";

  let { card, role }: { card: CardDetails; role: Role } = $props();

  const confirm = useConfirm();
  const suggestions = [
    { sign: "#", label: "Cards", search: (query: string, signal: AbortSignal) => suggestCards(query, signal, card.id) },
    { sign: "@", label: "People", search: async (query: string) => suggestPeople(query, await boardPeople.load(card.board_id)) },
  ];
  const mine = (comment: Comment) => comment.author?.id === store.me.user.id && atLeast(role, "commenter");
  let editing = $state<number | null>(null);
  /** Files for the next comment. They go out after its text. */
  let chosen = $state.raw<{ id: string; file: File }[]>([]);
  let picker = $state<HTMLInputElement>();
  const choose = (files: Iterable<File>) =>
    (chosen = [...chosen, ...[...files].filter((file) => uploads.fits(file)).map((file) => ({ id: crypto.randomUUID(), file }))]);

  async function add(body: string) {
    const files = chosen.map(({ file }) => file);
    const comment = await store.change(() => api.post<Comment>(`/cards/${card.id}/comments`, { body, with_files: files.length > 0 }));
    if (!comment) return false;
    chosen = [];
    uploads.add(card.id, files, comment.id);
    return true;
  }

  async function edit(comment: Comment, body: string) {
    if (body !== comment.body) await store.change(() => api.patch(`/comments/${comment.id}`, { body }));
    editing = null;
  }

  async function remove(comment: Comment) {
    const sure = await confirm({ title: "Delete the comment?", confirmLabel: "Delete", tone: "danger" });
    if (sure) await store.change(() => api.delete(`/comments/${comment.id}`));
  }

  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  const history = $derived(
    card.history.map((entry) => ({
      id: String(entry.id),
      title: `${nameOf(entry)} ${describe(entry)}`,
      time: `${date.format(new Date(entry.created_at))}, ${timeText(new Date(entry.created_at))}`,
      dateTime: entry.created_at,
    })),
  );
</script>

<section class="discussion" aria-labelledby="comments">
  <Heading level={2} size="sm" id="comments">Comments</Heading>
  <ul>
    {#each card.discussion as comment (comment.id)}
      <li class="comment" animate:shift transition:slide={{ duration: ms(200) }}>
        <Text size="sm" tone="muted">
          <strong>{nameOf(comment)}</strong>
          <RelativeTime value={comment.created_at} />{comment.edited_at ? ", edited" : ""}
        </Text>
        {#if editing === comment.id}
          <MessageComposer
            defaultValue={comment.body}
            allowEmpty={card.files.some((file) => file.comment_id === comment.id)}
            label="Comment"
            sendLabel="Save"
            {suggestions}
            onSend={(body) => edit(comment, body)}
          />
          <Button variant="ghost" size="sm" onclick={() => (editing = null)}>Cancel</Button>
        {:else}
          {#if comment.body}<CardText source={comment.body} />{/if}
          <Files {card} comment={comment.id} editable={mine(comment) || atLeast(role, "admin")} />
          <div class="comment__actions">
            {#if mine(comment)}<Button variant="ghost" size="sm" onclick={() => (editing = comment.id)}>Edit</Button>{/if}
            {#if mine(comment) || atLeast(role, "admin")}<Button variant="ghost" size="sm" onclick={() => remove(comment)}>Delete</Button>{/if}
          </div>
        {/if}
      </li>
    {/each}
  </ul>
  {#if atLeast(role, "commenter")}
    <MessageComposer label="New comment" placeholder="Write a comment" sendLabel="Add comment" {suggestions} allowEmpty={chosen.length > 0} onSend={add} onFiles={choose}>
      {#snippet header()}
        {#if chosen.length > 0}
          <AttachmentList
            label="Files for the comment"
            items={chosen.map(({ id, file }) => ({ id, name: file.name, size: file.size }))}
            onRemove={(id) => (chosen = chosen.filter((entry) => entry.id !== id))}
          />
        {/if}
      {/snippet}
      {#snippet actions()}
        <IconButton label="Add files to the comment" variant="ghost" size="sm" onclick={() => picker?.click()}><Paperclip /></IconButton>
      {/snippet}
    </MessageComposer>
    <input
      bind:this={picker}
      type="file"
      multiple
      hidden
      aria-label="Files for the comment"
      onchange={(event) => {
        choose([...(event.currentTarget.files ?? [])]);
        event.currentTarget.value = "";
      }}
    />
  {:else if card.discussion.length === 0}<Text size="sm" tone="muted">No comments</Text>{/if}
</section>

<Disclosure animate heading={`History (${card.history.length})`}>
  <Timeline aria-label="History" items={history} />
</Disclosure>
