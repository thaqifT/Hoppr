<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";

  type View = "status" | "activity" | "settings";

  let {
    platform,
    version,
    view,
    live,
    onView,
  }: {
    platform: string;
    version: string;
    view: View;
    live: "live" | "waiting" | "fault";
    onView: (v: View) => void;
  } = $props();

  const mac = $derived(platform === "macos");
  const osLabel = $derived(platform === "macos" ? "MACOS" : platform === "windows" ? "WINDOWS" : platform.toUpperCase());
  const win = getCurrentWindow();

  const tabs: { id: View; label: string }[] = [
    { id: "status", label: "Status" },
    { id: "activity", label: "Activity" },
    { id: "settings", label: "Settings" },
  ];
</script>

<header class="head" class:mac>
  <div class="brand" data-tauri-drag-region ondblclick={() => !mac && win.toggleMaximize()}>
    <span class="mark" aria-hidden="true">
      <svg viewBox="0 0 24 24" width="15" height="15">
        <path d="M5 17c3.2-1.1 5.4-3.2 6.6-6.2" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" />
        <circle cx="17.2" cy="7.2" r="2.5" fill="#fff" />
      </svg>
    </span>
    <span class="word">
      <b>HOPPR</b>
      <i>FIELD 01 · v{version}</i>
    </span>
  </div>

  <nav class="seg" aria-label="Views">
    {#each tabs as t (t.id)}
      <button
        class="tab"
        class:on={view === t.id}
        aria-current={view === t.id ? "page" : undefined}
        onclick={() => onView(t.id)}>{t.label}</button
      >
    {/each}
  </nav>

  <div class="right">
    <span class="live {live}">
      <span class="d"></span>{live === "live" ? "Live" : live === "waiting" ? "Waiting" : "Fault"}
    </span>
    {#if !mac}
      <div class="caps">
        <button class="cap" aria-label="Minimise" onclick={() => win.minimize()}>
          <svg viewBox="0 0 10 10" width="9" height="9"><path d="M2 5h6" stroke="currentColor" stroke-width="1.1" /></svg>
        </button>
        <button class="cap" aria-label="Maximise" onclick={() => win.toggleMaximize()}>
          <svg viewBox="0 0 10 10" width="9" height="9"><rect x="2.3" y="2.3" width="5.4" height="5.4" fill="none" stroke="currentColor" stroke-width="1.1" /></svg>
        </button>
        <button class="cap close" aria-label="Close" onclick={() => win.hide()}>
          <svg viewBox="0 0 10 10" width="9" height="9"><path d="M2.4 2.4l5.2 5.2M7.6 2.4L2.4 7.6" stroke="currentColor" stroke-width="1.1" /></svg>
        </button>
      </div>
    {/if}
  </div>
</header>

<style>
  .head {
    height: var(--head-h);
    flex: 0 0 auto;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 12px;
    padding: 0 12px 0 14px;
    border-bottom: 1px solid var(--line-2);
    background: var(--paper);
    position: relative;
    z-index: 3;
  }
  .head.mac { padding-left: 86px; }

  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    align-self: stretch;
  }
  .mark {
    width: 26px;
    height: 26px;
    border-radius: 4px;
    background: var(--ink);
    display: grid;
    place-items: center;
    flex: 0 0 auto;
  }
  .word { display: flex; flex-direction: column; line-height: 1.05; min-width: 0; }
  .word b {
    font-family: var(--sans);
    font-size: 12.5px;
    font-weight: 800;
    letter-spacing: 0.16em;
  }
  .word i {
    font-family: var(--mono);
    font-style: normal;
    font-size: 8.5px;
    letter-spacing: 0.13em;
    color: var(--mute);
    margin-top: 2px;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .seg {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--line-2);
    border-radius: 999px;
    background: var(--paper-2);
  }
  .tab {
    font-family: var(--mono);
    font-size: 9.5px;
    letter-spacing: 0.13em;
    text-transform: uppercase;
    color: var(--mute);
    background: none;
    border: 0;
    border-radius: 999px;
    padding: 5px 14px;
    cursor: pointer;
    transition:
      background 130ms var(--ease),
      color 130ms var(--ease),
      transform var(--press-ms) ease-out;
  }
  .tab:hover { color: var(--ink); }
  .tab:active { transform: var(--press); }
  .tab.on { background: var(--ink); color: var(--paper); }

  .right { display: flex; align-items: center; justify-content: flex-end; gap: 10px; }

  .live {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 1px solid var(--line-2);
    border-radius: 999px;
    padding: 4px 10px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.13em;
    text-transform: uppercase;
    color: var(--ink-soft);
  }
  .live .d { width: 5px; height: 5px; border-radius: 50%; background: var(--faint); }
  .live.live .d { background: var(--green); animation: breathe 2.4s ease-in-out infinite; }
  .live.live { border-color: #b6d3c1; color: var(--green); }
  .live.waiting .d { background: var(--amber); }
  .live.waiting { border-color: #e0cda8; color: var(--amber); }
  .live.fault .d { background: var(--red); }
  .live.fault { border-color: #e0bcb6; color: var(--red); }

  .caps { display: flex; gap: 4px; }
  .cap {
    width: 26px;
    height: 22px;
    display: grid;
    place-items: center;
    border: 1px solid var(--line-2);
    border-radius: 3px;
    background: var(--paper);
    color: var(--ink-soft);
    cursor: pointer;
    transition:
      border-color 120ms var(--ease),
      color 120ms var(--ease),
      background 120ms var(--ease),
      transform var(--press-ms) ease-out;
  }
  .cap:hover { border-color: var(--ink); color: var(--ink); }
  .cap:active { transform: var(--press); }
  .cap.close:hover { background: #c42b1c; border-color: #c42b1c; color: #fff; }
</style>
