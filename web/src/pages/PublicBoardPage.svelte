<!-- A board for everybody with the link. It knows nothing about the person and changes nothing. -->
<script lang="ts">
  import { AttachmentList, Dialog, Disclosure, EmptyState, Heading, Lightbox, Progress, Spinner, Stack, Text, Timeline } from "@cofob2/design-system-svelte";
  import { Markdown } from "@cofob2/design-system-markdown/svelte";
  import { CircleCheck, ListChecks, MessageSquare, Paperclip, TextAlignStart } from "@lucide/svelte";
  import DueBadge from "../components/DueBadge.svelte";
  import Labels from "../components/Labels.svelte";
  import People from "../components/People.svelte";
  import { describe } from "../lib/history";
  import { look } from "../lib/backdrop";
  import { withMentions } from "../lib/mentions.svelte";
  import { cardId, cardUrl, closeCard } from "../lib/router.svelte";
  import type { PublicBoard, PublicCard, PublicDetails, PublicFile } from "../lib/types";

  let { key }: { key: string } = $props();

  const root = $derived(`/api/public/${key}`);
  let board = $state.raw<PublicBoard | null>(null);
  let details = $state.raw<PublicDetails | null>(null);
  let status = $state<"loading" | "ready" | "gone" | "failed">("loading");
  const open = $derived(cardId());

  /** The browser keeps the last answer and its validator, so an answer without a change is small. */
  async function read<T>(path: string): Promise<T | null> {
    const answer = await fetch(path, { credentials: "omit", cache: "no-cache" });
    if (answer.status === 404) return null;
    if (!answer.ok) throw new Error(`The server answered with status ${answer.status}`);
    return answer.json();
  }

  async function load() {
    const card = open;
    try {
      const [next, nextCard] = await Promise.all([read<PublicBoard>(root), card ? read<PublicDetails>(`${root}/cards/${card}`) : null]);
      board = next;
      status = next ? "ready" : "gone";
      if (card === open) details = nextCard;
      if (next && card && !nextCard) closeCard();
    } catch {
      if (status === "loading") status = "failed";
    }
  }
  $effect(() => {
    void root;
    if (open !== details?.id) details = null;
    void load();
    const timer = setInterval(() => document.visibilityState === "visible" && void load(), 30_000);
    return () => clearInterval(timer);
  });

  const fileUrl = (file: PublicFile) => `${root}/files/${file.id}/${encodeURIComponent(file.name)}`;
  const isImage = ({ mime }: PublicFile) => /^image\/(png|jpeg|gif|webp|avif)$/.test(mime);
  const find = (id: number) => board?.lists.flatMap((list) => list.cards).find((card) => card.id === id);
  const names = (people: string[]) => people.map((name) => ({ name }));
  /** Files of the cards have a private address in the texts. */
  const text = (source: string) => withMentions(source.replaceAll("](/api/attachments/", `](${root}/files/`), find);
  const date = new Intl.DateTimeFormat("en", { dateStyle: "medium", timeStyle: "short" });
</script>

<svelte:head>
  <title>{board?.name ?? "Board"} · cfbrello</title>
  <meta name="robots" content="noindex" />
</svelte:head>

{#if status === "loading"}
  <main class="center"><Spinner label="Loading" /></main>
{:else if !board}
  <main class="center">
    {#if status === "gone"}
      <EmptyState title="No such board" description="The link is wrong, or the board is not public anymore." />
    {:else}<EmptyState title="No connection" description="The server does not answer. This page tries it again." />{/if}
  </main>
{:else}
  <div class="app public">
    <div class="panes cf-board">
      <div
        class="backdrop"
        data-tone={board.color}
        data-style={board.image ? "image" : board.style}
        style={board.image ? `--image: url("${root}/image"); --dim: ${board.dim}%` : undefined}
      ></div>
      <main data-look={look({ ...board, image_id: board.image ? 1 : null })}>
        <div class="board">
          <header class="board__header">
            <Heading level={1} size="lg">{board.name}</Heading>
            <Text size="sm" tone="muted">Public, read only</Text>
          </header>
          <div class="lists">
            {#each board.lists as list (list.id)}
              <div class="lists__item">
                <section class="cf-board__column column" data-tone={list.color} aria-label={list.name}>
                  <div class="cf-board__header">
                    <Heading level={2} size="sm" class="cf-board__title">{list.name}</Heading>
                    <span class="cf-board__count">{list.cards.length}</span>
                  </div>
                  <ul class="cf-board__list">
                    {#each list.cards as card (card.id)}<li class="cf-board__card">{@render tile(card)}</li>{/each}
                  </ul>
                  {#if list.cards.length === 0}<p class="cf-board__empty">No cards</p>{/if}
                </section>
              </div>
            {/each}
          </div>
        </div>
      </main>
    </div>
  </div>
{/if}

{#snippet tile(card: PublicCard)}
  <div class="cf-board__content tile" data-done={card.done || undefined}>
    {#if card.cover}<img class="tile__cover" src={fileUrl(card.cover)} alt="" loading="lazy" />{/if}
    {#if card.labels.length > 0}<Labels labels={card.labels} />{/if}
    <div class="tile__title">
      {#if card.done}<CircleCheck aria-label="Done" class="public__done" />{/if}
      <span><a class="cf-board__link" href={cardUrl(card.id)}>{card.title}</a></span>
      <small class="tile__id">#{card.id}</small>
    </div>
    {#if card.due || card.has_description || card.checklist_total || card.comments || card.attachments || card.assignees.length}
      <div class="tile__facts">
        {#if card.due}<DueBadge card={{ ...card, repeats: false }} />{/if}
        {#if card.has_description}<span title="Description"><TextAlignStart aria-label="Has a description" /></span>{/if}
        {#if card.checklist_total}<span title="Checklist"><ListChecks aria-label="Checklist" />{card.checklist_done}/{card.checklist_total}</span>{/if}
        {#if card.comments}<span title="Comments"><MessageSquare aria-label="Comments" />{card.comments}</span>{/if}
        {#if card.attachments}<span title="Attachments"><Paperclip aria-label="Attachments" />{card.attachments}</span>{/if}
        {#if card.assignees.length > 0}<People people={names(card.assignees)} />{/if}
      </div>
    {/if}
  </div>
{/snippet}

{#snippet files(list: PublicFile[])}
  {#if list.some(isImage)}
    <Lightbox>
      <ul class="pictures">
        {#each list.filter(isImage) as image (image.id)}
          <li><a href={fileUrl(image)}><img src={fileUrl(image)} alt={image.name} loading="lazy" /></a></li>
        {/each}
      </ul>
    </Lightbox>
  {/if}
  {#if list.length > 0}
    <AttachmentList label="Attachments" items={list.map((file) => ({ id: String(file.id), name: file.name, size: file.size, href: fileUrl(file) }))} />
  {/if}
{/snippet}

{#if open && board}
  <Dialog open title={details?.title ?? find(open)?.title ?? "Card"} size="lg" onOpenChange={(shown) => !shown && closeCard()}>
    {#if !details}
      <Spinner label="Loading" />
    {:else}
      {const card = $derived(details)}
      <Stack gap="lg">
        <div class="tile__facts">
          <span>#{card.id}, {card.list}{card.done ? ", done" : ""}</span>
          {#if card.due}<DueBadge card={{ ...card, repeats: false }} />{/if}
          {#if card.labels.length > 0}<Labels labels={card.labels} />{/if}
          {#if card.assignees.length > 0}<span><People people={names(card.assignees)} />{card.assignees.join(", ")}</span>{/if}
        </div>
        {#if card.description}<Markdown source={text(card.description)} size="full" headingOffset={2} externalLinks="new-tab" breaks />{/if}
        {#each card.checklists as checklist (checklist.id)}
          {const done = $derived(checklist.items.filter((item) => item.done).length)}
          <section aria-label={checklist.name}>
            <Stack gap="sm">
              <Heading level={3} size="sm">{checklist.name}</Heading>
              <Progress value={checklist.items.length ? Math.round((done / checklist.items.length) * 100) : 0} aria-label={`${done} of ${checklist.items.length} done`} />
              <ul class="public__items">
                {#each checklist.items as item, index (index)}<li data-done={item.done || undefined}>{item.done ? "✓" : "○"} {item.text}</li>{/each}
              </ul>
            </Stack>
          </section>
        {/each}
        {const own = $derived(card.files.filter((file) => file.comment_id === null))}
        {#if own.length > 0}
          <section aria-label="Attachments">
            <Stack gap="sm">
              <Heading level={3} size="sm">Attachments</Heading>
              {@render files(own)}
            </Stack>
          </section>
        {/if}
        {#if card.discussion.length > 0}
          <section class="discussion" aria-label="Comments">
            <Heading level={3} size="sm">Comments</Heading>
            <ul>
              {#each card.discussion as comment (comment.id)}
                <li class="comment">
                  <Text size="sm" tone="muted">{#if comment.author}<strong>{comment.author}</strong>, {/if}{date.format(new Date(comment.created_at))}</Text>
                  {#if comment.body}<Markdown source={text(comment.body)} size="full" headingOffset={2} externalLinks="new-tab" breaks />{/if}
                  {@render files(card.files.filter((file) => file.comment_id === comment.id))}
                </li>
              {/each}
            </ul>
          </section>
        {/if}
        {#if card.history.length > 0}
          <Disclosure heading={`History (${card.history.length})`}>
            <Timeline
              aria-label="History"
              items={card.history.map((entry) => ({
                id: String(entry.id),
                title: `${entry.author ?? "Somebody"} ${describe(entry)}`,
                time: date.format(new Date(entry.created_at)),
                dateTime: entry.created_at,
              }))}
            />
          </Disclosure>
        {/if}
      </Stack>
    {/if}
  </Dialog>
{/if}
