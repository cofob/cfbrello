<!-- Which notifications also come as a mail. -->
<script lang="ts">
  import { Alert, Button, Heading, Section, Stack, Switch, Text, toast } from "@cofob2/design-system-svelte";
  import { api, ApiError } from "../lib/api";
  import { kinds } from "../lib/notifications";
  import { store } from "../lib/store.svelte";
  import type { MailChoice } from "../lib/types";

  let choice = $state.raw<MailChoice | null>(null);
  let sending = $state(false);

  $effect(() => {
    void store.revision;
    api.get<MailChoice>("/mail").then((answer) => (choice = answer), (error) => {
      if (!(error instanceof ApiError)) throw error;
    });
  });

  function set(kind: keyof MailChoice, on: boolean) {
    if (!choice) return;
    const next = { ...choice, [kind]: on };
    void store.change(() => api.put("/mail", next), () => (choice = next));
  }

  async function test() {
    sending = true;
    const sent = await store.change(async () => {
      await api.post("/mail/test");
      return true;
    });
    sending = false;
    if (sent) toast({ title: "The mail is on its way", description: store.me.user.email ?? "", tone: "success" });
  }
</script>

<Section>
  <Stack gap="md">
    <div><Button href="/notifications" variant="secondary" size="sm">All notifications</Button></div>
    <Heading level={2} size="md">Mails</Heading>
    <Text>You see all notifications on the site. They can also come as a mail, some minutes later and several at once.</Text>
    {#if !store.me.mail}
      <Alert tone="info" title="This server sends no mails">
        {store.me.user.admin ? "The README tells how to set them up. Everything else works without them." : "You still see all notifications here."}
      </Alert>
    {:else if !store.me.user.email}
      <Alert tone="warning" title="Your account has no verified email address">Verify it where you sign in, and then sign in here again.</Alert>
    {:else if choice}
      <Text size="sm" tone="muted">They go to {store.me.user.email}.</Text>
      {#each Object.entries(kinds) as [kind, label] (kind)}
        <Switch {label} checked={choice[kind as keyof MailChoice]} onCheckedChange={(on) => set(kind as keyof MailChoice, on)} />
      {/each}
      {#if store.me.user.admin}
        <div><Button variant="secondary" size="sm" loading={sending} onclick={test}>Send a test mail</Button></div>
      {/if}
    {/if}
  </Stack>
</Section>
