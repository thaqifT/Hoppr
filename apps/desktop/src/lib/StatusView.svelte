<script lang="ts">
  import { api, ago, bytes, type Check, type Snapshot } from "./api";

  let { snap, refresh }: { snap: Snapshot; refresh: () => void } = $props();

  let hopping = $state(false);
  let message = $state("");
  let tone = $state<"ok" | "bad">("ok");
  let checks = $state<Check[] | null>(null);
  let busy = $state("");

  const live = $derived(snap.warp_connected && snap.running);
  const ip = $derived(snap.egress?.ip ?? null);
  const v4 = $derived(snap.egress?.ipv4 ?? null);
  const colo = $derived(snap.egress?.colo ?? null);

  async function hop() {
    if (hopping) return;
    hopping = true;
    message = "";
    checks = null;
    try {
      const r = await api.hop();
      if (r.moved) {
        tone = "ok";
        message = `Moved ${(r.before ?? "?").slice(0, 16)} → ${(r.after ?? "?").slice(0, 16)} in ${(r.ms / 1000).toFixed(1)} s.`;
      } else if (!r.verified) {
        tone = "bad";
        message = `Connected in ${(r.ms / 1000).toFixed(1)} s, but the address before the hop could not be read, so the move is unproven.`;
      } else {
        tone = "bad";
        message = `WARP handed back the same /64 after ${(r.ms / 1000).toFixed(1)} s. Press again.`;
      }
    } catch (e) {
      tone = "bad";
      message = String(e);
    }
    hopping = false;
    refresh();
  }

  async function doctor() {
    busy = "doctor";
    try {
      checks = await api.doctor();
    } finally {
      busy = "";
    }
  }

  async function sendContinue() {
    busy = "continue";
    try {
      await api.resume();
      tone = "ok";
      message = "Continue sent to the last session.";
    } catch (e) {
      tone = "bad";
      message = String(e);
    } finally {
      busy = "";
    }
  }
</script>

<section class="wire" class:live class:busy={hopping}>
  <div class="end">
    <span class="k">hoppr</span>
    <span class="mono num">:{snap.proxy_port}</span>
  </div>
  <div class="track"><i></i></div>
  <div class="end r">
    <span class="k">warp</span>
    <span class="mono num">:{snap.warp_proxy_port}</span>
  </div>
</section>

<section class="egress" class:hopping>
  <div class="head">
    <h2>Egress</h2>
    <span class="badge">{live ? "tunnelled" : "not tunnelled"}</span>
  </div>
  <p class="ip mono">{ip ?? "unreadable"}</p>
  <p class="sub">
    {#if colo}<span>{colo}</span>{/if}
    {#if v4}<span class="sep">·</span><span class="mono">{v4}</span>{/if}
    {#if !live}<span class="warn">WARP is not connected — nothing is being tunnelled.</span>{/if}
  </p>
</section>

<div class="act">
  <button class="btn primary" onclick={hop} disabled={hopping}>
    {hopping ? "Rotating…" : "Hop now"}
  </button>
  <button class="btn" onclick={doctor} disabled={!!busy}>{busy === "doctor" ? "Checking…" : "Run doctor"}</button>
  <button class="btn quiet" onclick={sendContinue} disabled={!!busy}>Send continue</button>
  {#if snap.cooldown_remaining > 0 && !hopping}
    <span class="cool num">{snap.cooldown_remaining}s cooldown</span>
  {/if}
</div>

{#if message}
  <p class="msg {tone}">{message}</p>
{/if}

{#if checks}
  <ul class="checks">
    {#each checks as c (c.name)}
      <li class={c.state.toLowerCase()}>
        <span class="mark" aria-hidden="true"></span>
        <span class="name">{c.name}</span>
        <span class="detail">{c.detail}</span>
        {#if c.remedy}<span class="remedy">{c.remedy}</span>{/if}
      </li>
    {/each}
  </ul>
{/if}

<div class="rows">
  <div class="row">
    <span class="k">OpenCode</span>
    <span class="v">
      {#if snap.wired}<span class="ok">wired</span>{:else}<span class="off">not wired</span>{/if}
      <span class="path mono">{snap.wiring_path}</span>
    </span>
  </div>
  <div class="row">
    <span class="k">Hops</span>
    <span class="v num">{snap.hops}{#if snap.last_hop_ms}<span class="muted"> · last {snap.last_hop_ms} ms</span>{/if}</span>
  </div>
  <div class="row">
    <span class="k">Last hop</span>
    <span class="v dim">{ago(snap.last_hop_at)}</span>
  </div>
  <div class="row">
    <span class="k">Traffic</span>
    <span class="v num dim">
      {snap.metrics.tunnels} tunnels · ↑{bytes(snap.metrics.bytes_up)} ↓{bytes(snap.metrics.bytes_down)}
      {#if snap.metrics.refused_host}<span class="muted"> · {snap.metrics.refused_host} refused</span>{/if}
    </span>
  </div>
  <div class="row">
    <span class="k">Watching</span>
    <span class="v dim mono small">{snap.log_path}</span>
  </div>
  <div class="row">
    <span class="k">Limits seen</span>
    <span class="v num dim">{snap.incidents}</span>
  </div>
</div>

{#if snap.last_error}
  <p class="err">{snap.last_error}</p>
{/if}

<p class="foot">
  <button class="link" onclick={() => api.openDataDir()}>Data folder</button>
  <span class="sep">·</span>
  <span>Hoppr {snap.version} · {snap.platform}</span>
</p>

<style>
  .wire {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 22px;
  }

  .end {
    display: flex;
    align-items: baseline;
    gap: 1px;
    font-size: 11.5px;
    color: var(--faint);
  }

  .end .k {
    letter-spacing: 0.02em;
  }

  .track {
    flex: 1;
    height: 2px;
    border-radius: 2px;
    background: var(--line-2);
    position: relative;
    overflow: hidden;
  }

  .track i {
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, var(--accent), transparent);
    opacity: 0;
  }

  .wire.live .track {
    background: linear-gradient(90deg, rgba(242, 102, 27, 0.25), rgba(242, 102, 27, 0.7));
  }

  .wire.live .track i {
    opacity: 1;
    animation: flow 3.6s linear infinite;
  }

  .wire.busy .track i {
    animation-duration: 0.7s;
  }

  @keyframes flow {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(100%);
    }
  }

  .egress {
    margin-bottom: 18px;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-bottom: 6px;
  }

  h2 {
    margin: 0;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--dim);
  }

  .badge {
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 20px;
    color: var(--dim);
    background: rgba(255, 255, 255, 0.055);
  }

  .ip {
    margin: 0;
    font-size: 21px;
    font-weight: 500;
    letter-spacing: -0.02em;
    color: var(--text);
    line-height: 1.3;
    word-break: break-all;
    transition: filter 220ms var(--ease), opacity 220ms var(--ease);
  }

  .ip:not(:empty) {
    animation: settle 420ms var(--ease) both;
  }

  .egress.hopping .ip {
    filter: blur(5px);
    opacity: 0.4;
  }

  @keyframes settle {
    from {
      filter: blur(4px);
      opacity: 0.3;
    }
  }

  .sub {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--faint);
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sep {
    opacity: 0.5;
  }

  .warn {
    color: var(--amber);
  }

  .act {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 16px 0 4px;
  }

  .cool {
    font-size: 12px;
    color: var(--faint);
  }

  .msg {
    margin: 12px 0 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--dim);
    padding-left: 11px;
    border-left: 1px solid var(--line-2);
  }

  .msg.ok {
    border-color: var(--green);
  }

  .msg.bad {
    border-color: var(--red);
    color: var(--text);
  }

  .checks {
    list-style: none;
    margin: 16px 0 0;
    padding: 0;
    border-top: 1px solid var(--line);
  }

  .checks li {
    display: grid;
    grid-template-columns: 14px 118px 1fr;
    gap: 10px;
    padding: 7px 0;
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
    align-items: baseline;
  }

  .mark {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--green);
    align-self: center;
  }

  .pass .mark {
    background: var(--green);
  }

  .fail .mark {
    background: var(--red);
  }

  .skip .mark {
    background: var(--faint);
  }

  .checks .name {
    color: var(--dim);
  }

  .checks .detail {
    color: var(--text);
    overflow-wrap: anywhere;
  }

  .fail .detail {
    color: var(--red);
  }

  .checks .remedy {
    grid-column: 3;
    color: var(--amber);
    font-size: 12px;
  }

  .rows {
    margin-top: 22px;
  }

  .row {
    display: flex;
    align-items: baseline;
    gap: 16px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
  }

  .row .k {
    flex: none;
    width: 108px;
    color: var(--dim);
    font-size: 12.5px;
  }

  .row .v {
    flex: 1;
    min-width: 0;
    text-align: right;
    font-size: 12.5px;
    display: flex;
    justify-content: flex-end;
    align-items: baseline;
    gap: 8px;
    overflow: hidden;
  }

  .row .v.dim {
    color: var(--dim);
  }

  .row .v.small,
  .small {
    font-size: 11.5px;
  }

  .path {
    color: var(--faint);
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
    max-width: 62%;
  }

  .ok {
    color: var(--green);
  }

  .off {
    color: var(--amber);
  }

  .muted {
    color: var(--faint);
  }

  .err {
    margin: 14px 0 0;
    font-size: 12px;
    color: var(--red);
    overflow-wrap: anywhere;
  }

  .foot {
    margin: 18px 0 0;
    font-size: 11.5px;
    color: var(--faint);
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .link {
    color: var(--dim);
    font-size: 11.5px;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
  }

  .link:hover {
    color: var(--text);
    text-decoration-color: var(--accent);
  }
</style>
