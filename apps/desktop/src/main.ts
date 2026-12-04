import "./app.css";
import App from "./App.svelte";
import { mount } from "svelte";

// A webview's default context menu is a browser menu: Reload, Save as, Print,
// Inspect. None of those belong to this app, and there is no native equivalent
// to offer on read-only chrome. Text fields keep the platform menu because
// cut/copy/paste is real editing; everything else is swallowed.
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement | null;
  if (!t?.closest("input, textarea, .log")) e.preventDefault();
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

/**
 * Browser reflexes the webview still has: reload, print, find, zoom, history.
 * An app does not do these, so they are swallowed before anything else sees
 * them. Text editing keys are untouched.
 */
window.addEventListener(
  "keydown",
  (e) => {
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key;
    if (k === "F3" || k === "F5" || k === "F7" || k === "F12") {
      e.preventDefault();
      return;
    }
    if (mod && "rRpPfFgGuU+-=0".includes(k) && k.length === 1) {
      e.preventDefault();
      return;
    }
    if (e.altKey && (k === "ArrowLeft" || k === "ArrowRight")) e.preventDefault();
    if (k === "Escape" && (document.activeElement as HTMLElement | null)?.tagName === "INPUT") {
      (document.activeElement as HTMLElement).blur();
    }
  },
  { capture: true },
);

/**
 * A failed mount used to leave nothing but the page background, which reads as
 * a dead app. Paint the reason instead so the window always says something.
 */
function report(what: unknown) {
  const target = document.getElementById("app");
  if (!target || target.dataset.failed) return;
  target.dataset.failed = "1";
  const text = what instanceof Error ? `${what.name}: ${what.message}\n${what.stack ?? ""}` : String(what);
  target.innerHTML = "";
  const pre = document.createElement("pre");
  pre.style.cssText =
    "margin:0;padding:22px;font:11px/1.6 ui-monospace,Consolas,monospace;color:#b8402f;white-space:pre-wrap;word-break:break-word;user-select:text;cursor:text";
  pre.textContent = `Hoppr failed to start\n\n${text}`;
  target.appendChild(pre);
}

window.addEventListener("error", (e) => report(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => report(e.reason));

try {
  mount(App, { target: document.getElementById("app")! });
} catch (e) {
  report(e);
  throw e;
}
