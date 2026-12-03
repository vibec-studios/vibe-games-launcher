import "@fontsource-variable/inter";
import "./styles/tokens.css";
import "./styles/app.css";

import { mount } from "svelte";
import App from "./App.svelte";
import { applyTheme } from "./lib/theme.svelte";
import { router } from "./lib/router.svelte";

applyTheme();
router.interceptLinks(document);

const target = document.getElementById("app");
if (!target) throw new Error("#app fehlt");

export default mount(App, { target });
