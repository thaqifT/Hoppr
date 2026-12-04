<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";

  let { platform }: { platform: string } = $props();
  const win = getCurrentWindow();

  const mac = $derived(platform === "macos");
</script>

<header class="titlebar" data-tauri-drag-region class:mac>
  {#if !mac}
    <div class="brand" data-tauri-drag-region>
      <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true">
        <path
          d="M4 15c0-4.4 3.6-8 8-8s8 3.6 8 8"
          fill="none"
          stroke="#6ea8fe"
          stroke-width="2.2"
          stroke-linecap="round"
        />
        <circle cx="12" cy="17" r="2.4" fill="#6ea8fe" />
      </svg>
      <span>Hoppr</span>
    </div>
    <div class="win-buttons">
      <button class="wbtn" title="Minimize" onclick={() => win.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M2 5h6" stroke="currentColor" stroke-width="1" /></svg>
      </button>
      <button class="wbtn" title="Maximize" onclick={() => win.toggleMaximize()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><rect x="2.5" y="2.5" width="5" height="5" fill="none" stroke="currentColor" stroke-width="1" /></svg>
      </button>
      <button class="wbtn close" title="Close" onclick={() => win.hide()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M2.5 2.5l5 5M7.5 2.5l-5 5" stroke="currentColor" stroke-width="1" /></svg>
      </button>
    </div>
  {:else}
    <div class="mac-drag" data-tauri-drag-region></div>
  {/if}
</header>

<style>
  .titlebar {
    height: var(--title-h);
    display: flex;
    align-items: center;
    flex: none;
    border-bottom: 1px solid var(--line-soft);
    background: var(--bg);
  }

  .titlebar.mac {
    padding-left: 78px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 7px;
    padding-left: 14px;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.2px;
    color: var(--dim);
  }

  .mac-drag {
    flex: 1;
    height: 100%;
  }

  .win-buttons {
    display: flex;
    margin-left: auto;
    height: 100%;
  }

  .wbtn {
    width: 46px;
    height: 100%;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--dim);
    display: grid;
    place-items: center;
    padding: 0;
  }

  .wbtn:hover {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text);
  }

  .wbtn.close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
