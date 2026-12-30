<script lang="ts">
  import {
    Button,
    Disclosure,
    Heading,
    MessageComposer,
    RelativeTime,
    Text,
    Timeline,
    useConfirm,
  } from "@cofob2/design-system-svelte";
  import { slide } from "svelte/transition";
  import { api } from "../lib/api";
  import { dueText, timeText } from "../lib/dates";
  import { suggestCards } from "../lib/mentions.svelte";
  import { ms, shift } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import type { Activity, CardDetails, Comment } from "../lib/types";
  import CardText from "./CardText.svelte";

  let { card }: { card: CardDetails } = $props();

  const confirm = useConfirm();
  const suggestions = [
    { sign: "#", label: "Cards", search: (query: string, signal: AbortSignal) => suggestCards(query, signal, card.id) },
  ];
  let editing = $state<number | null>(null);

  const actor = (name: string) => ({ ui: "You", google: "Google", auto: "Automation" })[name] ?? name.replace(/^mcp:/, "");

  async function add(body: string) {
    return (await store.change(() => api.post<Comment>(`/cards/${card.id}/comments`, { body }))) !== undefined;
  }

  async function edit(comment: Comment, body: string) {
    if (body !== comment.body) await store.change(() => api.patch(`/comments/${comment.id}`, { body }));
    editing = null;
  }

  async function remove(comment: Comment) {
    const sure = await confirm({ title: "Delete the comment?", confirmLabel: "Delete", tone: "danger" });
    if (sure) await store.change(() => api.delete(`/comments/${comment.id}`));
  }

  const describe = (activity: Activity) => text(activity) + (activity.data.rule ? ` (automation of ${activity.data.rule})` : "");

  function text({ kind, data }: Activity): string {
    if (kind === "due_changed") return data.to ? `set the due date to ${dueText(data.to)}` : "removed the due date";
    if (kind === "labels_changed") return data.to ? `set the labels to ${data.to}` : "removed the labels";
    const texts: Record<string, string> = {
      created: `added the card to ${data.list}`,
      renamed: `renamed the card from "${data.from}"`,
      described: "changed the description",
      moved: `moved the card from ${data.from} to ${data.to}`,
      done: "marked the card as done",
      reopened: "opened the card again",
      archived: "archived the card",
      restored: "restored the card",
            checklist_added: `added the checklist ${data.name}`,
      checklist_deleted: `deleted the checklist ${data.name}`,
      item_checked: `completed ${data.text}`,
      item_unchecked: `opened ${data.text} again`,
      attachment_added: `attached ${data.name}`,
      attachment_deleted: `deleted the file ${data.name}`,
    };
    return texts[kind] ?? kind;
  }

  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium" });
  const history = $derived(
    card.history.map((entry) => ({
      id: String(entry.id),
      title: `${actor(entry.actor)} ${describe(entry)}`,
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
          <strong>{actor(comment.actor)}</strong>
          <RelativeTime value={comment.created_at} />{comment.edited_at ? ", edited" : ""}
        </Text>
        {#if editing === comment.id}
          <MessageComposer
            defaultValue={comment.body}
            label="Comment"
            sendLabel="Save"
            {suggestions}
            onSend={(body) => edit(comment, body)}
          />
          <Button variant="ghost" size="sm" onclick={() => (editing = null)}>Cancel</Button>
        {:else}
          <CardText source={comment.body} />
          <div class="comment__actions">
            <Button variant="ghost" size="sm" onclick={() => (editing = comment.id)}>Edit</Button>
            <Button variant="ghost" size="sm" onclick={() => remove(comment)}>Delete</Button>
          </div>
        {/if}
      </li>
    {/each}
  </ul>
  <MessageComposer label="New comment" placeholder="Write a comment" sendLabel="Add comment" {suggestions} onSend={add} />
</section>

<Disclosure animate heading={`History (${card.history.length})`}>
  <Timeline aria-label="History" items={history} />
</Disclosure>
