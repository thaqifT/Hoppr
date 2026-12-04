<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  let lines = $state<string[]>([]);
  let follow = $state(true);
  let box: HTMLDivElement | undefined = $state();

  async function pull() {
    try {
      const text = await invoke<string>("tail_log", { lines: 400 });
      lines = text.split("\n").filter((l) => l.length > 0);
      if (follow) queueMicrotask(() => box && (box.scrollTop = box.scrollHeight));
    } catch {
      /* the log may not exist yet */
    }
  }

  onMount(() => {
    pull();
    const t = setInterval(pull, 1500);
    return () => clearInterval(t);
  });

  function onScroll() {
    if (!box) return;
    follow = box.scrollHeight - box.scrollTop - box.clientHeight < 30;
  }
</script>

<div class="head">
  <span class="count num">{lines.length} lines</span>
  <span class="spacer"></span>
  <button class="btn sm quiet" class:on={follow} onclick={() => (follow = !follow)}>
    {follow ? "Following" : "Follow"}
  </button>
  <button class="btn sm quiet" onclick={pull}>Refresh</button>
</div>

<div class="log scroll" bind:this={box} onscroll={onScroll}>
  {#if lines.length === 0}
    <p class="empty">Nothing written yet. OpenCode logs appear here as it runs.</p>
  {:else}
    {#each lines as line, i (i)}
      <p class="ln">{line}</p>
    {/each}
  {/if}
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 10px;
  }

  .count {
    font-size: 11.5px;
    color: var(--faint);
  }

  .spacer {
    flex: 1;
  }

  .btn.on {
    color: var(--accent);
  }

  .log {
    height: calc(100vh - var(--title-h) - var(--tool-h) - 96px);
    min-height: 180px;
    padding: 10px 12px;
    border-radius: var(--r);
    background: var(--sink);
    border: 1px solid var(--line);
    user-select: text;
    cursor: text;
  }

  .ln {
    margin: 0;
    font-family: ui-monospace, "SF Mono", "Cascadia Mono", "Consolas", monospace;
    font-size: 11.5px;
    line-height: 1.55;
    color: #b9b2a8;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    tab-size: 2;
  }

  .ln:nth-child(n) {
    border-left: 0;
  }

  .empty {
    margin: 0;
    font-size: 12.5px;
    color: var(--faint);
  }
</style>
