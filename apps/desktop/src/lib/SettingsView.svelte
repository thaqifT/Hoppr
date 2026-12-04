<script lang="ts">
  import { untrack } from "svelte";
  import { api, type Settings, type Snapshot } from "./api";

  let { snap, onSaved }: { snap: Snapshot; onSaved: () => void } = $props();

  let form = $state<Settings>(
    untrack(() => ({
      warp_proxy_port: snap.warp_proxy_port,
      hoppr_proxy_port: snap.proxy_port,
      allowlist_only: snap.allowlist_only,
      auto_hop: true,
      hop_cooldown_secs: 20,
      rotate_on_stale: true,
      hide_on_close: true,
      launch_at_login: false,
    })),
  );

  let timer: ReturnType<typeof setTimeout> | null = null;
  let saved = $state(false);

  function commit(next: Partial<Settings>) {
    form = { ...form, ...next };
    saved = false;
    if (timer) clearTimeout(timer);
    timer = setTimeout(async () => {
      await api.save(form);
      saved = true;
      onSaved();
      setTimeout(() => (saved = false), 1400);
    }, 380);
  }
</script>

<div class="view scroll">
  <section class="card">
    <div class="line">
      <span class="label">WARP proxy port</span>
      <span class="hint">warp-cli proxy listens here</span>
      <input
        type="number"
        min="1"
        max="65535"
        value={form.warp_proxy_port}
        oninput={(e) => commit({ warp_proxy_port: Number(e.currentTarget.value) })}
      />
    </div>
    <div class="line">
      <span class="label">Hoppr proxy port</span>
      <span class="hint">OpenCode points here</span>
      <input
        type="number"
        min="1"
        max="65535"
        value={form.hoppr_proxy_port}
        oninput={(e) => commit({ hoppr_proxy_port: Number(e.currentTarget.value) })}
      />
    </div>
    <div class="line">
      <span class="label">Hop cooldown</span>
      <span class="hint">seconds between automatic hops</span>
      <input
        type="number"
        min="5"
        max="600"
        value={form.hop_cooldown_secs}
        oninput={(e) => commit({ hop_cooldown_secs: Number(e.currentTarget.value) })}
      />
    </div>
  </section>

  <section class="card">
    <label class="line">
      <span class="label">Hop automatically</span>
      <span class="hint">rotate when OpenCode reports a limit</span>
      <input type="checkbox" checked={form.auto_hop} onchange={(e) => commit({ auto_hop: e.currentTarget.checked })} />
    </label>
    <label class="line">
      <span class="label">OpenCode only</span>
      <span class="hint">refuse every other host at the proxy</span>
      <input
        type="checkbox"
        checked={form.allowlist_only}
        onchange={(e) => commit({ allowlist_only: e.currentTarget.checked })}
      />
    </label>
    <label class="line">
      <span class="label">Rotate when stale</span>
      <span class="hint">re-hop if the address did not change</span>
      <input
        type="checkbox"
        checked={form.rotate_on_stale}
        onchange={(e) => commit({ rotate_on_stale: e.currentTarget.checked })}
      />
    </label>
  </section>

  <section class="card">
    <label class="line">
      <span class="label">Close hides window</span>
      <span class="hint">stay in the tray, keep proxying</span>
      <input
        type="checkbox"
        checked={form.hide_on_close}
        onchange={(e) => commit({ hide_on_close: e.currentTarget.checked })}
      />
    </label>
    <label class="line">
      <span class="label">Launch at login</span>
      <span class="hint">start hidden, no window</span>
      <input
        type="checkbox"
        checked={form.launch_at_login}
        onchange={(e) => commit({ launch_at_login: e.currentTarget.checked })}
      />
    </label>
  </section>

  <section class="card">
    <div class="line">
      <span class="label">Wiring</span>
      <span class="hint mono ellipsis" title={snap.wiring_path}>{snap.wiring_path}</span>
      <button onclick={() => (snap.wired ? api.unwire() : api.wire()).then(onSaved)}>
        {snap.wired ? "Unwire" : "Wire"}
      </button>
    </div>
    <div class="line">
      <span class="label">Binary</span>
      <span class="hint mono ellipsis" title={snap.opencode_path ?? "not found"}>
        {snap.opencode_path ?? "opencode not found"}
      </span>
    </div>
  </section>

  <div class="foot">
    <span class="faint">Hoppr {snap.version} · {snap.platform}</span>
    <span class="spacer"></span>
    {#if saved}<span class="saved">saved</span>{/if}
  </div>
</div>

<style>
  .view {
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    flex: 1;
    min-height: 0;
  }

  .card {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    padding: 4px 14px;
    contain: content;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line-soft);
    margin: 0;
  }

  .line:last-child {
    border-bottom: 0;
  }

  .label {
    width: 138px;
    flex: none;
    color: var(--text);
  }

  .hint {
    color: var(--faint);
    font-size: 11.5px;
    flex: 1;
    min-width: 0;
  }

  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }

  input[type="checkbox"] {
    appearance: none;
    width: 34px;
    height: 20px;
    border-radius: 10px;
    background: #2a313b;
    border: 1px solid var(--line);
    position: relative;
    transition: background 140ms ease-out;
    flex: none;
    margin: 0;
  }

  input[type="checkbox"]::after {
    content: "";
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #c8cfda;
    transition: transform 140ms ease-out;
  }

  input[type="checkbox"]:checked {
    background: #2f6f4f;
    border-color: #3d8a63;
  }

  input[type="checkbox"]:checked::after {
    transform: translateX(14px);
    background: #eaf6ee;
  }

  .foot {
    display: flex;
    align-items: center;
    color: var(--faint);
    font-size: 11.5px;
    padding: 0 2px;
  }

  .saved {
    color: var(--green);
    font-size: 11.5px;
  }
</style>
