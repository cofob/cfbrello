import "@cofob2/design-system-css/index.css";
import "@cofob2/design-system-editor/styles.css";
import "@cofob2/design-system-markdown/styles.css";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { applySavedAppearance } from "./lib/appearance";

applySavedAppearance();
mount(App, { target: document.querySelector("#app")! });

// After an update of the server, an old page asks for files that are gone.
addEventListener("vite:preloadError", () => location.reload());
if (import.meta.env.PROD) void navigator.serviceWorker?.register("/sw.js");
