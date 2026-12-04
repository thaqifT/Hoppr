<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";

  let lines = $state<string[]>([]);
  let following = $state(true);
  let pane: HTMLDivElement | undefined = $state();

  async function pull() {
    try {
      lines = await api.tailLog(400);
      if (following) requestAnimationFrame(scrollToEnd);
    } catch {
      /* the log file may not exist yet */
    }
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

  const isHit = (l: string) => /free[- ]?limit|quota|exceed/i.test(l);
</script>

<div class="logwrap">
  <div class="logbar">
    <span class="left">
      <b>{lines.length}</b> lines <span>/</span> opencode.log
    </span>
    <span class="right">
      <button class="btn sm" class:primary={following} onclick={() => (following = !following)}>
        {following ? "● Following" : "○ Follow"}
      </button>
      <button class="btn sm" onclick={pull}>↻ Refresh</button>
    </span>
  </div>

  <div class="log" bind:this={pane}>
    {#if lines.length === 0}
      <div class="empty">
        <span class="box">
          <svg viewBox="0 0 24 24" width="14" height="14">
            <path d="M5 4h11l3 3v13H5z" fill="none" stroke="currentColor" stroke-width="1.3" />
            <path d="M8 10h8M8 14h8M8 18h5" stroke="currentColor" stroke-width="1.3" />
          </svg>
        </span>
        <span class="t">Nothing written yet</span>
        <span class="p">
          OpenCode logs stream here automatically while sessions run. Hoppr watches for
          free-limit walls.
        </span>
      </div>
    {:else}
      {#each lines as l, i (i)}
        <div class="ln" class:hit={isHit(l)}>{l}</div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .logwrap { height: calc(100vh - var(--head-h) - var(--foot-h) - 40px); }
</style>
