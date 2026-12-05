<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import TitleBar from "./lib/TitleBar.svelte";
  import StatusView from "./lib/StatusView.svelte";
  import ActivityView from "./lib/ActivityView.svelte";
  import SettingsView from "./lib/SettingsView.svelte";
  import { api, onState, type Snapshot } from "./lib/api";
  import Icon from "./lib/Icon.svelte";

  type View = "status" | "activity" | "settings";

  let snap = $state<Snapshot | null>(null);
  let view = $state<View>("status");
  let bootError = $state("");
  let bodyEl = $state<HTMLElement | null>(null);

  // Switching tabs starts at the top. Retaining scroll across views is browser
  // behaviour, and it is how the hero ended up half off-screen once.
  $effect(() => {
    view;
    if (bodyEl) bodyEl.scrollTop = 0;
  });

  const live = $derived<"live" | "waiting" | "fault">(
    !snap ? "waiting" : snap.last_error ? "fault" : snap.warp_connected ? "live" : "waiting",
  );
  const os = $derived(
    (snap?.platform ?? "windows") === "macos" ? "MACOS" : (snap?.platform ?? "windows").toUpperCase(),
  );
  const footLeft = $derived(
    view === "activity"
      ? "TAILING LOCAL LOG AND HISTORY"
      : view === "settings"
        ? "CHANGES APPLY IMMEDIATELY"
        : "READS OPENCODE'S OWN DATABASE",
  );

  async function refresh() {
    try {
      snap = await api.snapshot();
      bootError = "";
    } catch (e) {
      bootError = String(e);
    }
  }

  onMount(() => {
    let stopState: (() => void) | undefined;
    let stopNav: (() => void) | undefined;
    let timer: number | undefined;

    refresh().then(() => {
      timer = window.setInterval(refresh, 2000);
    });

    onState((s) => (snap = s)).then((un) => (stopState = un));
    listen<string>("navigate", (e) => {
      if (e.payload === "status" || e.payload === "activity" || e.payload === "settings") {
        view = e.payload;
      }
    }).then((un) => (stopNav = un));

    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      if (e.key === ",") {
        e.preventDefault();
        view = "settings";
      } else if (e.key === "1") {
        e.preventDefault();
        view = "status";
      } else if (e.key === "2") {
        e.preventDefault();
        view = "activity";
      } else if (e.key === "3") {
        e.preventDefault();
        view = "settings";
      }
    };
    window.addEventListener("keydown", onKey);

    return () => {
      window.clearInterval(timer);
      window.removeEventListener("keydown", onKey);
      stopState?.();
      stopNav?.();
    };
  });
</script>

{#if !snap}
  <div class="boot">
    {#if bootError}
      <p class="be">Could not read state from the agent.<br /><code>{bootError}</code></p>
    {/if}
  </div>
{:else}
  <TitleBar
    platform={snap.platform}
    version={snap.version}
    view={view}
    live={live}
    onView={(v) => (view = v)}
  />

  <main class="body scroll" bind:this={bodyEl}>
    {#key view}
      <div class="enter">
        {#if view === "status"}
          <StatusView {snap} {refresh} />
        {:else if view === "activity"}
          <ActivityView {snap} />
        {:else}
          <SettingsView {snap} onSaved={refresh} />
        {/if}
      </div>
    {/key}
  </main>

  <footer class="foot">
    <span class="left">
      <button class="link" onclick={() => api.openDataDir()} title="Open the Hoppr data folder">
        <Icon name="folder" size={11} />
        Data folder
      </button>
      <span class="fnote">{footLeft}</span>
    </span>
    <span class="right">HOPPR {snap.version} · {os} &nbsp;&nbsp;/&nbsp;&nbsp; LOCAL-ONLY · ZERO TELEMETRY</span>
  </footer>
{/if}

<style>
  .boot {
    flex: 1;
    background: var(--paper);
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .be {
    font-family: var(--mono);
    font-size: 11px;
    line-height: 1.7;
    color: var(--red);
    max-width: 520px;
    text-align: center;
  }
  .be code { font-size: 10px; color: var(--mute); word-break: break-all; }

  .enter { animation: enter 160ms var(--ease); }
  @keyframes enter {
    from { opacity: 0; transform: translateY(4px); }
    to { opacity: 1; transform: none; }
  }

  .foot .right { letter-spacing: 0.12em; }
</style>
