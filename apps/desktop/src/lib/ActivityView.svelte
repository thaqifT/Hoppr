<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  let lines = $state<string[]>([]);
  let pane: HTMLDivElement | undefined = $state();
  let follow = $state(true);

  async function pull() {
    try {
      lines = await invoke<string[]>("tail_log", { lines: 300 });
      if (follow) queueMicrotask(() => pane?.scrollTo({ top: pane.scrollHeight }));
    } catch {
      // the log may not exist yet; keep the pane empty rather than shouting
    }
  }

  onMount(() => {
    pull();
    const id = setInterval(pull, 2000);
    return () => clearInterval(id);
  });

  function onScroll() {
    if (!pane) return;
    follow = pane.scrollHeight - pane.scrollTop - pane.clientHeight < 24;
  }
</script>

<div class="view">
  <div class="bar">
    <span class="label">opencode.log</span>
    <span class="faint">{lines.length} lines</span>
    <span class="spacer"></span>
    <label class="follow">
      <input type="checkbox" bind:checked={follow} />
      follow
    </label>
  </div>
  <div class="pane scroll mono" bind:this={pane} onscroll={onScroll}>
    {#if lines.length === 0}
      <div class="empty">nothing logged yet</div>
    {:else}
      {#each lines as line, i (i)}
        <div class="ln">{line}</div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .view {
    padding: 14px 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: 1;
    min-height: 0;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 2px;
  }

  .label {
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
  }

  .spacer {
    flex: 1;
  }

  .faint {
    color: var(--faint);
    font-size: 11.5px;
  }

  .follow {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--dim);
    font-size: 11.5px;
  }

  .follow input {
    appearance: none;
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1px solid var(--line);
    background: var(--panel-2);
    margin: 0;
  }

  .follow input:checked {
    background: #2f6f4f;
    border-color: #3d8a63;
  }

  .pane {
    flex: 1;
    min-height: 0;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 8px 10px;
    user-select: text;
    cursor: text;
  }

  .ln {
    white-space: pre-wrap;
    word-break: break-word;
    color: #a9b3c2;
    font-size: 11px;
    line-height: 1.5;
    padding: 1px 0;
  }

  .empty {
    color: var(--faint);
    font-size: 11.5px;
    padding: 4px 2px;
  }
</style>
