<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Snapshot, type TimelineEvent } from "./api";
  import Icon from "./Icon.svelte";

  let { snap }: { snap: Snapshot } = $props();

  let lines = $state<string[]>([]);
  let following = $state(true);
  let query = $state("");
  let spinning = $state(false);
  let pane: HTMLDivElement | undefined = $state();
  let mode = $state<"log" | "history">("log");

  const shown = $derived(
    query.trim()
      ? lines.filter((l) => l.toLowerCase().includes(query.trim().toLowerCase()))
      : lines,
  );
  const hits = $derived(lines.filter(isHit).length);

  // Newest first. Defensive `?? []` because a running dev build can briefly be
  // older than the frontend after a hot reload.
  const events = $derived((snap.events ?? []).slice().reverse());
  const hopEvents = $derived((snap.events ?? []).filter((e) => e.kind === "hop"));
  const moved = $derived(hopEvents.filter((e) => e.moved).length);
  const avgMs = $derived(
    hopEvents.length
      ? Math.round(hopEvents.reduce((sum, e) => sum + e.ms, 0) / hopEvents.length)
      : 0,
  );

  async function pull() {
    try {
      lines = await api.tailLog(400);
      if (following) requestAnimationFrame(scrollToEnd);
    } catch {
      /* the log file may not exist yet */
    }
  }

  async function refresh() {
    spinning = true;
    await pull();
    // Long enough to read as a turn, short enough not to feel stuck.
    window.setTimeout(() => (spinning = false), 420);
  }

  function scrollToEnd() {
    if (pane) pane.scrollTop = pane.scrollHeight;
  }

  onMount(() => {
    pull();
    const t = window.setInterval(() => {
      if (following) pull();
    }, 1500);
    return () => window.clearInterval(t);
  });

  function isHit(l: string) {
    return /free[- ]?limit|quota|exceed/i.test(l);
  }

  function clock(ts: number) {
    return new Date(ts).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  }

  function when(ts: number) {
    const d = new Date(ts);
    const today = new Date();
    const sameDay =
      d.getFullYear() === today.getFullYear() &&
      d.getMonth() === today.getMonth() &&
      d.getDate() === today.getDate();
    return sameDay
      ? clock(ts)
      : d.toLocaleDateString([], { month: "short", day: "numeric" }) + " " + clock(ts);
  }

  function dur(ms: number) {
    if (!ms) return "—";
    return (ms / 1000).toFixed(1) + " s";
  }

  function short(ip: string | null) {
    if (!ip) return "—";
    return ip.length > 22 ? ip.slice(0, 22) + "…" : ip;
  }

  function what(e: TimelineEvent) {
    if (e.kind === "hop") {
      return `${short(e.before)} → ${short(e.after)}${e.colo ? ` · ${e.colo}` : ""}`;
    }
    return e.message ?? "—";
  }

  function full(e: TimelineEvent) {
    if (e.kind === "hop") {
      return `${e.before ?? "—"} → ${e.after ?? "—"}${e.colo ? ` · ${e.colo}` : ""}`;
    }
    return e.message ?? "—";
  }

  function badge(e: TimelineEvent) {
    if (e.kind === "hop") return e.moved ? "MOVED" : "UNCHANGED";
    return e.kind.toUpperCase();
  }
</script>

<div class="logwrap">
  <div class="modebar">
    <div class="modes" role="tablist" aria-label="Activity mode">
      <button
        role="tab"
        aria-selected={mode === "log"}
        class:on={mode === "log"}
        onclick={() => (mode = "log")}
      >
        Log
      </button>
      <button
        role="tab"
        aria-selected={mode === "history"}
        class:on={mode === "history"}
        onclick={() => (mode = "history")}
      >
        History
      </button>
    </div>
    <span class="modehint">
      {mode === "log" ? "LIVE TAIL · LOCAL FILE" : "LAST 200 EVENTS · NEWEST FIRST"}
    </span>
  </div>

  {#if mode === "log"}
    <div class="logbar">
      <span class="left">
        <span class="count"><b>{shown.length}</b><i>/{lines.length}</i> lines</span>
        <span class="sep"></span>
        <span class="file">opencode.log</span>
        {#if hits > 0}
          <span class="hitpill" title="Lines that look like a free-limit wall">
            <Icon name="warn" size={11} />{hits}
          </span>
        {/if}
      </span>
      <span class="right">
        <span class="findbox">
          <Icon name="search" size={12} />
          <input
            class="find"
            type="search"
            placeholder="Filter"
            bind:value={query}
            spellcheck="false"
          />
        </span>
        <button
          class="btn sm icon"
          class:primary={following}
          onclick={() => (following = !following)}
          title={following ? "Pause following" : "Resume following"}
          aria-label={following ? "Pause following" : "Resume following"}
          aria-pressed={following}
        >
          <Icon name={following ? "pause" : "play"} size={12} />
        </button>
        <button
          class="btn sm icon"
          class:spinning
          onclick={refresh}
          title="Reload the tail"
          aria-label="Reload the tail"
        >
          <Icon name="refresh" size={12} />
        </button>
      </span>
    </div>

    <div class="log" bind:this={pane}>
      {#if lines.length === 0}
        <div class="empty">
          <span class="box">
            <Icon name="doctor" size={18} />
          </span>
          <span class="t">Nothing written yet</span>
          <span class="p">
            OpenCode logs stream here automatically while sessions run. Hoppr watches for
            free-limit walls.
          </span>
        </div>
      {:else if shown.length === 0}
        <div class="empty">
          <span class="t">No match</span>
          <span class="p">Nothing in the last {lines.length} lines contains “{query}”.</span>
        </div>
      {:else}
        {#each shown as l, i (i)}
          <div class="ln" class:hit={isHit(l)}>{l}</div>
        {/each}
      {/if}
    </div>
  {:else}
    <div class="history">
      <div class="hstats">
        <div class="htile">
          <span class="micro">Hops</span>
          <span class="hv">{snap.hops}</span>
        </div>
        <div class="htile">
          <span class="micro">Moved</span>
          <span class="hv">{moved}<small> / {hopEvents.length}</small></span>
        </div>
        <div class="htile">
          <span class="micro">Avg hop</span>
          <span class="hv">{dur(avgMs)}</span>
        </div>
        <div class="htile">
          <span class="micro">Limits</span>
          <span class="hv">{snap.incidents}</span>
        </div>
      </div>

      <div class="hlist">
        {#if events.length === 0}
          <div class="hempty">
            <span class="box"><Icon name="doctor" size={18} /></span>
            <span class="t">No history yet</span>
            <span class="p">
              Limits, hops and continues will appear here as they happen. Everything stays
              in Hoppr's own state file.
            </span>
          </div>
        {:else}
          {#each events as e (e.at + e.kind + e.ms)}
            <div class="ev {e.kind}">
              <span class="ewhen">{when(e.at)}</span>
              <span class="ebadge {e.kind}">{badge(e)}</span>
              <span class="ewhat" title={full(e)}>{what(e)}</span>
              {#if e.kind === "hop"}
                <span class="ems">{dur(e.ms)}</span>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .logwrap {
    /* Matches .body's vertical padding exactly (20 top + 24 bottom). A 40px
       guess here pushed the log 4px past the footer. */
    height: calc(100vh - var(--head-h) - var(--foot-h) - 44px);
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }

  .logbar {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 0 2px;
  }

  /* Activity has two meanings now: the raw tail, and what Hoppr itself did.
     Tabs keep them one click apart without another top-level view. */
  .modebar {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 2px;
  }
  .modes {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--paper-2);
    border: 1px solid var(--line);
    border-radius: 4px;
  }
  .modes button {
    border: 0;
    background: transparent;
    color: var(--mute);
    font-family: var(--mono);
    font-size: 9.5px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    padding: 3px 10px;
    border-radius: 2px;
    cursor: pointer;
    transition: background 100ms var(--ease), color 100ms var(--ease);
  }
  .modes button.on { background: var(--ink); color: var(--paper); }
  .modehint {
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.12em;
    color: var(--faint);
  }

  .history {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  .hstats {
    flex: 0 0 auto;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 1px;
    background: var(--line);
    border: 1px solid var(--line);
    border-radius: var(--r);
    overflow: hidden;
  }
  .htile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px var(--s3);
    background: var(--paper);
  }
  .hv {
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.03em;
    font-variant-numeric: tabular-nums;
  }
  .hv small { font-size: 11px; font-weight: 500; color: var(--faint); }

  .hlist {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: var(--r);
    background: var(--paper);
  }
  .ev {
    display: grid;
    grid-template-columns: 92px 78px minmax(0, 1fr) 56px;
    align-items: center;
    gap: 8px;
    padding: 7px 11px;
    border-bottom: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 10px;
  }
  .ev:last-child { border-bottom: 0; }
  .ewhen { color: var(--faint); letter-spacing: 0.04em; font-variant-numeric: tabular-nums; }
  .ebadge {
    justify-self: start;
    padding: 1px 6px;
    border: 1px solid var(--line-2);
    border-radius: 999px;
    font-size: 8.5px;
    letter-spacing: 0.1em;
    color: var(--mute);
  }
  .ebadge.limit { color: var(--amber); border-color: #e0cda8; background: #faf4e6; }
  .ebadge.hop { color: var(--green); border-color: #b7dcc4; background: #edf7f0; }
  .ebadge.error { color: var(--red); border-color: #e5c1bb; background: #fbeeec; }
  .ewhat {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink-soft);
    user-select: text;
  }
  .ems { text-align: right; color: var(--faint); font-variant-numeric: tabular-nums; }

  .hempty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--s2);
    padding: var(--s12) var(--s5);
    text-align: center;
  }
  .hempty .box {
    width: 34px;
    height: 34px;
    border: 1px solid var(--line-2);
    border-radius: 4px;
    display: grid;
    place-items: center;
    color: var(--mute);
  }
  .hempty .t {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.11em;
    text-transform: uppercase;
  }
  .hempty .p {
    font-family: var(--mono);
    font-size: 10.5px;
    line-height: 1.6;
    color: var(--mute);
    max-width: 380px;
  }
  .left { display: flex; align-items: center; gap: 9px; min-width: 0; }
  .count {
    font-family: var(--mono);
    font-size: 9.5px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--mute);
    font-variant-numeric: tabular-nums;
  }
  .count b { color: var(--ink); font-weight: 700; }
  .count i { font-style: normal; color: var(--faint); }
  .sep { width: 1px; height: 11px; background: var(--line-2); }
  .file {
    font-family: var(--mono);
    font-size: 9.5px;
    letter-spacing: 0.1em;
    color: var(--faint);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hitpill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.1em;
    color: var(--amber);
    border: 1px solid #e0cda8;
    border-radius: 999px;
    padding: 2px 7px 2px 5px;
  }

  .right { display: flex; align-items: center; gap: 6px; }

  .findbox {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    height: 24px;
    border: 1px solid var(--line-2);
    border-radius: 3px;
    background: var(--paper-2);
    color: var(--faint);
    transition: border-color 120ms var(--ease), color 120ms var(--ease);
  }
  .findbox:focus-within { border-color: var(--accent); color: var(--accent); outline: 2px solid var(--accent); outline-offset: 1px; }
  .find {
    width: 132px;
    border: 0;
    background: none;
    color: var(--ink);
    font-family: var(--mono);
    font-size: 10px;
    letter-spacing: 0.06em;
    padding: 0;
    user-select: text;
  }
  .find:focus { outline: none; }
  .find::placeholder {
    color: var(--faint);
    text-transform: uppercase;
    letter-spacing: 0.12em;
    font-size: 9px;
  }
  .find::-webkit-search-cancel-button { display: none; }

  .btn.icon { padding: 0; width: 24px; height: 24px; justify-content: center; }
  .btn.icon:active { transform: var(--press); }
  .btn.spinning :global(svg) { animation: turn 420ms var(--ease); }
  @keyframes turn {
    from { transform: rotate(0); }
    to { transform: rotate(360deg); }
  }
</style>
