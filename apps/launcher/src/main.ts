import "@fontsource-variable/inter";
import "@fontsource/barlow-condensed/latin-600.css";
import "@fontsource/barlow-condensed/latin-700.css";
import "@fontsource/barlow-condensed/latin-ext-600.css";
import "@fontsource/barlow-condensed/latin-ext-700.css";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { app } from "./lib/state.svelte";

// Kontextmenü des Browsers ausblenden (außer in Eingabefeldern), damit sich die App nativ anfühlt.
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea, [contenteditable]")) e.preventDefault();
});

mount(App, { target: document.getElementById("app")! });
app.init();
