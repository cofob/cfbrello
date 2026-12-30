<script lang="ts">
  import { applyTheme, SegmentedControl, Select, Stack, Switch } from "@cofob2/design-system-svelte";
  import { transition } from "../lib/motion.svelte";
  import { store } from "../lib/store.svelte";
  import { theme } from "../lib/theme.svelte";
  import { colors, type Color, type Preferences } from "../lib/types";

  const preferences = $derived(store.me.preferences);
  const set = (patch: Partial<Preferences>) => void transition(() => void store.setPreferences(patch), { kind: "look" });
  const options = (names: Record<string, string>) => Object.entries(names).map(([value, label]) => ({ value, label }));

  function setTheme(next: string) {
    void transition(
      () => {
        theme.preference = next as typeof theme.preference;
        applyTheme(theme.preference);
      },
      { kind: "look" },
    );
  }
</script>

<Stack gap="lg">
  <SegmentedControl
    label="Theme"
    options={options({ system: "System", light: "Light", dark: "Dark" })}
    bind:value={() => theme.preference, setTheme}
  />
  <fieldset class="colors">
    <legend class="cf-field__label">Accent color</legend>
    <label title="Default">
      <input class="colors__default" type="radio" name="accent" checked={preferences.accent === null} aria-label="Default" onchange={() => set({ accent: null })} />
    </label>
    {#each colors as color (color)}
      <label data-tone={color} title={color}>
        <input type="radio" name="accent" checked={preferences.accent === color} aria-label={color} onchange={() => set({ accent: color as Color })} />
      </label>
    {/each}
  </fieldset>
  <SegmentedControl
    label="Density"
    options={options({ dense: "Dense", compact: "Compact", comfortable: "Comfortable" })}
    bind:value={() => preferences.density, (density) => set({ density: density as Preferences["density"] })}
  />
  <SegmentedControl
    label="Corners"
    options={options({ square: "Square", normal: "Normal", round: "Round" })}
    bind:value={() => preferences.corners, (corners) => set({ corners: corners as Preferences["corners"] })}
  />
  <SegmentedControl
    label="Width of lists"
    options={options({ narrow: "Narrow", normal: "Normal", wide: "Wide" })}
    bind:value={() => preferences.list_width, (width) => set({ list_width: width as Preferences["list_width"] })}
  />
  <SegmentedControl
    label="Surface of lists"
    options={options({ solid: "Solid", glass: "Glass" })}
    bind:value={() => preferences.list_surface, (surface) => set({ list_surface: surface as Preferences["list_surface"] })}
  />
  <Switch label="Show covers on cards" bind:checked={() => !preferences.hide_covers, (show) => set({ hide_covers: !show })} />
  <Switch label="Show done cards on boards" bind:checked={() => !preferences.hide_done, (show) => set({ hide_done: !show })} />
  <Switch label="Animations" bind:checked={() => !preferences.still, (move) => set({ still: !move })} />
  <Select
    label="First page"
    options={options({ boards: "Boards", last: "Last board", inbox: "Inbox", planner: "Planner" })}
    bind:value={() => preferences.start_page, (page) => set({ start_page: page as Preferences["start_page"] })}
  />
  <Select
    label="First day of the week"
    options={options({ auto: "From the region", 1: "Monday", 6: "Saturday", 0: "Sunday" })}
    bind:value={() => String(preferences.week_start ?? "auto"), (day) => set({ week_start: day === "auto" ? null : Number(day) })}
  />
  <Select
    label="Time"
    options={options({ auto: "From the region", h24: "24 hours", h12: "12 hours" })}
    bind:value={() => preferences.clock, (clock) => set({ clock: clock as Preferences["clock"] })}
  />
</Stack>
