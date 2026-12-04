<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";

  let { platform = "windows" }: { platform?: string } = $props();

  const mac = $derived(platform === "macos");
  const win = getCurrentWindow();
</script>

<header class="bar" class:mac data-tauri-drag-region>
  {#if !mac}
    <div class="brand" data-tauri-drag-region>
      <svg viewBox="0 0 20 20" aria-hidden="true">
        <path d="M3 15.4c3.6-.6 6.6-3 9.2-7.4" fill="none" stroke="var(--accent)" stroke-width="2.2" stroke-linecap="round" />
        <circle cx="13.6" cy="6.2" r="2.6" fill="var(--accent)" />
      </svg>
      <span>Hoppr</span>
    </div>
  {/if}

  <div class="drag" data-tauri-drag-region></div>

  {#if !mac}
    <div class="controls">
      <button class="c" aria-label="Minimise" onclick={() => win.minimize()}>
        <svg viewBox="0 0 10 10"><path d="M2 5h6" stroke="currentColor" stroke-width="1.1" /></svg>
      </button>
      <button class="c" aria-label="Maximise" onclick={() => win.toggleMaximize()}>
        <svg viewBox="0 0 10 10"><rect x="2.3" y="2.3" width="5.4" height="5.4" fill="none" stroke="currentColor" stroke-width="1.1" /></svg>
      </button>
      <button class="c close" aria-label="Hide" onclick={() => win.hide()}>
        <svg viewBox="0 0 10 10"><path d="M2.6 2.6l4.8 4.8M7.4 2.6L2.6 7.4" stroke="currentColor" stroke-width="1.1" /></svg>
      </button>
    </div>
  {/if}
</header>

<style>
  .bar {
    height: var(--title-h);
    flex: none;
    display: flex;
    align-items: center;
    background: var(--sink);
    border-bottom: 1px solid var(--line);
    position: relative;
    z-index: 5;
  }

  .bar.mac {
    background: transparent;
    border-bottom: 0;
    position: absolute;
    inset: 0 0 auto 0;
    pointer-events: none;
  }

  .bar.mac .drag {
    pointer-events: auto;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 12px 0 14px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.01em;
    color: var(--dim);
  }

  .brand svg {
    width: 15px;
    height: 15px;
    display: block;
  }

  .drag {
    flex: 1;
    height: 100%;
  }

  .controls {
    display: flex;
    height: 100%;
  }

  .c {
    width: 44px;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--dim);
    transition: background 100ms linear, color 100ms linear;
  }

  .c svg {
    width: 10px;
    height: 10px;
  }

  .c:hover {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text);
  }

  .c.close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
