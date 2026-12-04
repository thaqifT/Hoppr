import "./app.css";
import App from "./App.svelte";
import { mount } from "svelte";

// The webview has no history, no reload and no zoom — those three are what
// make a page feel like a page. This is the only place the shell touches them.
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement | null;
  if (!t?.closest(".scroll, input, textarea")) e.preventDefault();
});

window.addEventListener(
  "wheel",
  (e) => {
    if (e.ctrlKey || e.metaKey) e.preventDefault();
  },
  { passive: false },
);

window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => e.preventDefault());

const app = mount(App, { target: document.getElementById("app")! });

export default app;
