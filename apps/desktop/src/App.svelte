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

  async function refresh() {
    snap = await api.snapshot();
  }

  onMount(() => {
    refresh();
    let stop: (() => void) | undefined;
    onState((s) => (snap = s)).then((un) => (stop = un));

    let stopNav: (() => void) | undefined;
    listen<string>("navigate", (e) => {
      if (e.payload === "status" || e.payload === "activity" || e.payload === "settings") {
        view = e.payload as View;
      }
    }).then((un) => (stopNav = un));

    // Keyboard is the native menu's job, but these are cheap and local.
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
    <div class="body">
      <nav class="side">
        <button class="item" class:on={view === "status"} onclick={() => (view = "status")}>
          <span class="dot {snap.warp_connected ? 'green' : 'amber'}"></span>
          Status
        </button>
        <button class="item" class:on={view === "activity"} onclick={() => (view = "activity")}>
          <span class="ico">≡</span>
          Activity
        </button>
        <button class="item" class:on={view === "settings"} onclick={() => (view = "settings")}>
          <span class="ico">⚙</span>
          Settings
        </button>
      </nav>
      <main class="main">
        {#if view === "status"}
          <StatusView {snap} {refresh} />
        {:else if view === "activity"}
          <ActivityView />
        {:else}
          <SettingsView {snap} onSaved={refresh} />
        {/if}
      </main>
    </div>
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

  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .side {
    width: 164px;
    flex: none;
    padding: 10px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    border-right: 1px solid var(--line-soft);
    background: #0d0f13;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    text-align: left;
    padding: 7px 9px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--dim);
    font-size: 12.5px;
  }

  .item:hover {
    background: rgba(255, 255, 255, 0.045);
    color: var(--text);
  }

  .item.on {
    background: rgba(255, 255, 255, 0.075);
    color: var(--text);
  }

  .ico {
    width: 8px;
    display: inline-block;
    text-align: center;
    color: var(--faint);
    font-size: 12px;
  }

  .main {
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
  }

  .boot {
    height: 100%;
    background: var(--bg);
  }
</style>
