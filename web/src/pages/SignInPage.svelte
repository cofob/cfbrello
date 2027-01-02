<script lang="ts">
  import { BlueLine, Button, Heading, Stack, Text } from "@cofob2/design-system-svelte";
  import { route } from "../lib/router.svelte";
</script>

<main class="center">
  <Stack gap="md" align="center">
    <Heading level={1} size="2xl"><BlueLine>cfbrello</BlueLine></Heading>
    <Text tone="muted">A kanban board for you and your teams.</Text>
    <Button href={`/auth/login?return_to=${encodeURIComponent(route.path + route.query)}`}>Sign in</Button>
  </Stack>
</main>
