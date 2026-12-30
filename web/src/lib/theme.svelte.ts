import type { ThemePreference } from "@cofob2/design-system-svelte";

const saved = localStorage.getItem("cf-theme");

/** ThemeProvider saves it for the script that runs before the first paint. */
export const theme = $state<{ preference: ThemePreference }>({
  preference: saved === "light" || saved === "dark" ? saved : "system",
});
