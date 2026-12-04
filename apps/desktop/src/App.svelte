<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, onState, type Snapshot } from "./lib/api";
  import TitleBar from "./lib/TitleBar.svelte";
  import StatusView from "./lib/StatusView.svelte";
  import SettingsView from "./lib/SettingsView.svelte";
  import ActivityView from "./lib/ActivityView.svelte";

  type View = "status" | "activity" | "settings";

  let view = $state<View>("status");
  let snap = $state<Snapshot | null>(null);

  const tabs: { id: View; label: string }[] = [
    { id: "status", label: "Status" },
    { id: "activity", label: "Activity" },
    { id: "settings", label: "Settings" },
  ];

  async function refresh() {
    snap = await api.snapshot();
  }

  const live = $derived(!!snap && snap.warp_connected && snap.running);
  const tone = $derived(!snap ? "grey" : snap.last_error ? "red" : live ? "green" : "amber");
  const stateWord = $derived(!snap ? "" : snap.last_error ? "Fault" : live ? "Live" : "Waiting");

  onMount(() => {
    refresh();
    let stop: (() => void) | undefined;
    onState((s) => (snap = s)).then((un) => (stop = un));

    let stopNav: (() => void) | undefined;
    listen<string>("navigate", (e) => {
      const p = e.payload;
      if (p === "status" || p === "activity" || p === "settings") view = p;
    }).then((un) => (stopNav = un));

    const onKey = (e: KeyboardEvent) => {
      const meta = e.metaKey || e.ctrlKey;
      if (meta && e.key === ",") {
        e.preventDefault();
        view = "settings";
      }
      if (meta && e.key.toLowerCase() === "1") view = "status";
      if (meta && e.key.toLowerCase() === "2") view = "activity";
      if (meta && e.key.toLowerCase() === "3") view = "settings";
    };
    window.addEventListener("keydown", onKey);

    return () => {
      stop?.();
      stopNav?.();
      window.removeEventListener("keydown", onKey);
    };
  });
</script>

{#if snap}
  <div class="shell">
    <TitleBar platform={snap.platform} />

    <div class="tool">
      <div class="seg" role="tablist" aria-label="Sections">
        {#each tabs as t (t.id)}
          <button
            role="tab"
            aria-selected={view === t.id}
            class:on={view === t.id}
            onclick={() => (view = t.id)}>{t.label}</button
          >
        {/each}
      </div>

      <div class="now">
        <span class="dot {tone}"></span>
        <span class="word">{stateWord}</span>
      </div>
    </div>

    <main class="content scroll">
      {#key view}
        <div class="pane">
          {#if view === "status"}
            <StatusView {snap} {refresh} />
          {:else if view === "activity"}
            <ActivityView />
          {:else}
            <SettingsView {snap} onSaved={refresh} />
          {/if}
        </div>
      {/key}
    </main>
  </div>
{:else}
  <div class="boot"></div>
{/if}

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }

  .tool {
    flex: none;
    height: var(--tool-h);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 14px;
    border-bottom: 1px solid var(--line);
    background: var(--sink);
    -webkit-app-region: no-drag;
  }

  .seg {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.045);
  }

  .seg button {
    height: 24px;
    padding: 0 12px;
    border-radius: 5px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--dim);
    transition: background 110ms linear, color 110ms linear;
  }

  .seg button:hover {
    color: var(--text);
  }

  .seg button.on {
    background: var(--raise);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.4), inset 0 0 0 1px var(--line);
  }

  .now {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--dim);
  }

  .word {
    letter-spacing: 0.01em;
  }

  .content {
    flex: 1;
    min-height: 0;
  }

  .pane {
    padding: 22px 22px 26px;
    animation: enter 160ms var(--ease) both;
  }

  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }

  .boot {
    height: 100%;
    background: var(--bg);
  }
</style>
