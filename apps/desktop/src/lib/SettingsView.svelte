<script lang="ts">
  import { api, type Settings, type Snapshot } from "./api";

  let { snap, onSaved }: { snap: Snapshot; onSaved: () => void } = $props();

  let form = $state<Settings>({
    warp_proxy_port: snap.warp_proxy_port,
    hoppr_proxy_port: snap.proxy_port,
    allowlist_only: snap.allowlist_only,
    auto_hop: true,
    hop_cooldown_secs: 20,
    rotate_on_stale: true,
    hide_on_close: true,
    launch_at_login: false,
  });

  $effect(() => {
    api.settings().then((s) => {
      if (s) form = s;
    });
  });
  let saved = $state(false);
  let wiring = $state("");

  let timer: ReturnType<typeof setTimeout> | undefined;

  function commit() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      await api.save(form);
      saved = true;
      onSaved();
      setTimeout(() => (saved = false), 1400);
    }, 320);
  }

  function set<K extends keyof Settings>(k: K, v: Settings[K]) {
    form[k] = v;
    commit();
  }

  function num(e: Event, k: keyof Settings, min: number, max: number) {
    const v = Math.min(max, Math.max(min, Number((e.target as HTMLInputElement).value) || min));
    set(k, v as never);
    (e.target as HTMLInputElement).value = String(v);
  }

  async function toggleWire() {
    wiring = "…";
    try {
      if (snap.wired) {
        await api.unwire();
        wiring = "unwired";
      } else {
        await api.wire();
        wiring = "wired";
      }
      onSaved();
    } catch (e) {
      wiring = String(e);
    }
    setTimeout(() => (wiring = ""), 2200);
  }
</script>

<div class="rows">
  <div class="row">
    <span class="k">Hoppr port</span>
    <span class="v"><input class="mono num" type="number" min="1024" max="65535" value={form.hoppr_proxy_port} oninput={(e) => num(e, "hoppr_proxy_port", 1024, 65535)} /></span>
  </div>
  <div class="row">
    <span class="k">WARP port</span>
    <span class="v"><input class="mono num" type="number" min="1024" max="65535" value={form.warp_proxy_port} oninput={(e) => num(e, "warp_proxy_port", 1024, 65535)} /></span>
  </div>
  <div class="row">
    <span class="k">Hop cooldown</span>
    <span class="v">
      <input class="mono num" type="number" min="0" max="600" value={form.hop_cooldown_secs} oninput={(e) => num(e, "hop_cooldown_secs", 0, 600)} />
      <span class="unit">seconds</span>
    </span>
  </div>
</div>

<h3 class="section">Behaviour</h3>

<div class="rows">
  <div class="row">
    <span class="k">Auto hop</span>
    <span class="v">
      <span class="hint">Rotate when a limit appears</span>
      <button class="sw" class:on={form.auto_hop} role="switch" aria-checked={form.auto_hop} aria-label="Auto hop" onclick={() => set("auto_hop", !form.auto_hop)}><i></i></button>
    </span>
  </div>
  <div class="row">
    <span class="k">Allowlist only</span>
    <span class="v">
      <span class="hint">Refuse anything but OpenCode</span>
      <button class="sw" class:on={form.allowlist_only} role="switch" aria-checked={form.allowlist_only} aria-label="Allowlist only" onclick={() => set("allowlist_only", !form.allowlist_only)}><i></i></button>
    </span>
  </div>
  <div class="row">
    <span class="k">Rotate on stale</span>
    <span class="v">
      <span class="hint">Re-key if the address did not move</span>
      <button class="sw" class:on={form.rotate_on_stale} role="switch" aria-checked={form.rotate_on_stale} aria-label="Rotate on stale" onclick={() => set("rotate_on_stale", !form.rotate_on_stale)}><i></i></button>
    </span>
  </div>
  <div class="row">
    <span class="k">Close hides</span>
    <span class="v">
      <span class="hint">Keep running in the tray</span>
      <button class="sw" class:on={form.hide_on_close} role="switch" aria-checked={form.hide_on_close} aria-label="Close hides" onclick={() => set("hide_on_close", !form.hide_on_close)}><i></i></button>
    </span>
  </div>
  <div class="row">
    <span class="k">Launch at login</span>
    <span class="v">
      <span class="hint">Start hidden, stay in the tray</span>
      <button class="sw" class:on={form.launch_at_login} role="switch" aria-checked={form.launch_at_login} aria-label="Launch at login" onclick={() => set("launch_at_login", !form.launch_at_login)}><i></i></button>
    </span>
  </div>
</div>

<h3 class="section">Wiring</h3>

<div class="rows">
  <div class="row">
    <span class="k">OpenCode</span>
    <span class="v">
      <span class="state" class:ok={snap.wired}>{snap.wired ? "wired" : "not wired"}</span>
      <button class="btn sm" onclick={toggleWire}>{snap.wired ? "Unwire" : "Wire"}</button>
    </span>
  </div>
  <div class="row">
    <span class="k">Service file</span>
    <span class="v dim mono small ellipsis" title={snap.wiring_path}>{snap.wiring_path}</span>
  </div>
  <div class="row">
    <span class="k">OpenCode binary</span>
    <span class="v dim mono small ellipsis" title={snap.opencode_path ?? "not found"}>{snap.opencode_path ?? "not found"}</span>
  </div>
</div>

{#if wiring}
  <p class="note">{wiring}</p>
{/if}

<p class="foot">
  {#if saved}<span class="saved">Saved</span>{:else}<span>Changes apply immediately</span>{/if}
</p>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
  }

  .row .k {
    flex: none;
    width: 148px;
    color: var(--text);
    font-size: 12.5px;
  }

  .row .v {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
  }

  .rows {
    border-top: 1px solid var(--line);
    margin-top: 4px;
  }

  input[type="number"] {
    width: 74px;
    height: 26px;
    padding: 0 8px;
    text-align: right;
    border-radius: 6px;
    border: 1px solid var(--line-2);
    background: var(--sink);
    color: var(--text);
    font-size: 12.5px;
    user-select: text;
  }

  input[type="number"]:focus {
    border-color: var(--accent);
    outline: none;
  }

  input::-webkit-outer-spin-button,
  input::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .unit {
    color: var(--faint);
    font-size: 12px;
    width: 52px;
  }

  .hint {
    color: var(--faint);
    font-size: 12px;
    text-align: right;
  }

  .sw {
    width: 34px;
    height: 20px;
    flex: none;
    border-radius: 20px;
    background: #3a3632;
    position: relative;
    transition: background 160ms var(--ease);
  }

  .sw i {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #e8e3dc;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.5);
    transition: transform 160ms var(--ease);
  }

  .sw.on {
    background: var(--accent);
  }

  .sw.on i {
    transform: translateX(14px);
  }

  .state {
    font-size: 12.5px;
    color: var(--amber);
  }

  .state.ok {
    color: var(--green);
  }

  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
    max-width: 340px;
  }

  .note {
    margin: 12px 0 0;
    font-size: 12px;
    color: var(--dim);
  }

  .foot {
    margin: 20px 0 0;
    font-size: 11.5px;
    color: var(--faint);
    min-height: 16px;
  }

  .saved {
    color: var(--green);
    animation: fade 200ms var(--ease) both;
  }

  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
