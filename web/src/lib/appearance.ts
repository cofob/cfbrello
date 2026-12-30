import type { Preferences } from "./types";

const KEY = "appearance";

/** Shows the preferences with attributes of the page. The stylesheet does the rest. */
export function applyAppearance(preferences: Preferences) {
  const { dataset } = document.documentElement;
  dataset.density = preferences.density;
  dataset.corners = preferences.corners;
  dataset.listWidth = preferences.list_width;
  dataset.listSurface = preferences.list_surface;
  toggle("accent", preferences.accent);
  toggle("still", preferences.still ? "" : null);
  toggle("hideCovers", preferences.hide_covers ? "" : null);
  localStorage.setItem(KEY, JSON.stringify(preferences));
}

function toggle(name: string, value: string | null) {
  if (value === null) delete document.documentElement.dataset[name];
  else document.documentElement.dataset[name] = value;
}

/** Until the server answers, the page looks as it did the last time. */
export function applySavedAppearance() {
  const saved = localStorage.getItem(KEY);
  if (saved) applyAppearance(JSON.parse(saved));
  else document.documentElement.dataset.density = "compact";
}
