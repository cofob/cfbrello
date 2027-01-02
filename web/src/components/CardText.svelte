<!-- Markdown of a card, in which `#123` is a link to another card and `@anna` is a person. -->
<script lang="ts">
  import { Markdown } from "@cofob2/design-system-markdown/svelte";
  import { mentionedIds, mentions, mentionsPeople, withMentions } from "../lib/mentions.svelte";
  import { store } from "../lib/store.svelte";

  let { source }: { source: string } = $props();

  const ids = $derived(mentionedIds(source));
  $effect(() => {
    // The other cards can get another title.
    void store.revision;
    mentions.load(ids);
  });
  const tree = $derived(ids.length > 0 || mentionsPeople(source) ? withMentions(source, mentions.get, store.people) : source);
</script>

<Markdown source={tree} size="full" headingOffset={2} externalLinks="new-tab" breaks />
