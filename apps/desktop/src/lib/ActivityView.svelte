<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import Icon from "./Icon.svelte";

  let lines = $state<string[]>([]);
  let following = $state(true);
  let query = $state("");
  let spinning = $state(false);
  let pane: HTMLDivElement | undefined = $state();

  const shown = $derived(
    query.trim()
      ? lines.filter((l) => l.toLowerCase().includes(query.trim().toLowerCase()))
      : lines,
  );
  const hits = $derived(lines.filter(isHit).length);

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
</script>

<div class="logwrap">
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
        <span class="p">Nothing in the last {lines.length} lines contains €œ{query}€.</span>
      </div>
    {:else}
      {#each shown as l, i (i)}
        <div class="ln" class:hit={isHit(l)}>{l}</div>
      {/each}
    {/if}
  </div>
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
