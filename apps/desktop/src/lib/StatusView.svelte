<script lang="ts">
  import { api, ago, bytes, type Check, type Snapshot } from "./api";

  let { snap, refresh }: { snap: Snapshot; refresh: () => void } = $props();

  let busy = $state<"hop" | "doctor" | "resume" | null>(null);
  let checks = $state<Check[] | null>(null);
  let message = $state<string | null>(null);
  let messageKind = $state<"ok" | "bad">("ok");

  const state = $derived(!snap.running ? "Stopped" : snap.warp_connected ? "Connected" : "Waiting for WARP");
  const tone = $derived(!snap.running ? "grey" : snap.warp_connected ? "green" : "amber");

  async function hop() {
    busy = "hop";
    message = null;
    try {
      const r = await api.hop();
      if (r.moved) {
        message = `Moved. ${(r.before ?? "?").slice(0, 18)} -> ${(r.after ?? "?").slice(0, 18)} in ${r.ms} ms.`;
        messageKind = "ok";
      } else if (!r.verified) {
        message = `Connected in ${r.ms} ms, but the address before the hop could not be measured, so the move is unproven.`;
        messageKind = "bad";
      } else {
        message = `Still on the same /64 after ${r.ms} ms. WARP handed back the same address; press Hop again.`;
        messageKind = "bad";
      }
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      busy = null;
      refresh();
    }
  }

  async function doctor() {
    busy = "doctor";
    try {
      checks = await api.doctor();
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      busy = null;
    }
  }

  async function resume() {
    busy = "resume";
    message = null;
    try {
      message = await api.resume();
      messageKind = "ok";
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      busy = null;
    }
  }
</script>

<div class="view scroll">
  <section class="hero">
    <div class="dot {tone}"></div>
    <div class="hero-text">
      <div class="state">{state}</div>
      <div class="egress mono">
        {#if snap.egress}
          {snap.egress.ip}{#if snap.egress.colo}&nbsp;·&nbsp;{snap.egress.colo}{/if}
        {:else}
          no egress yet
        {/if}
      </div>
    </div>
    <button class="primary" onclick={hop} disabled={busy !== null}>
      {busy === "hop" ? "Hopping…" : "Hop now"}
    </button>
  </section>

  <section class="card">
    <div class="line">
      <span class="label">Hoppr proxy</span>
      <span class="value mono">http://127.0.0.1:{snap.proxy_port}</span>
    </div>
    <div class="line">
      <span class="label">WARP proxy</span>
      <span class="value mono">socks5 127.0.0.1:{snap.warp_proxy_port}</span>
    </div>
    <div class="line">
      <span class="label">OpenCode</span>
      <span class="value">
        {#if snap.wired}
          <span class="dot green"></span> wired
        {:else}
          <span class="dot grey"></span> not wired
        {/if}
      </span>
    </div>
    <div class="line">
      <span class="label">WARP client</span>
      <span class="value mono">{snap.warp_version ?? "not found"}</span>
    </div>
    <div class="line">
      <span class="label">Hops</span>
      <span class="value mono">
        {snap.hops} · last {snap.last_hop_ms ? `${snap.last_hop_ms} ms` : "—"}
        {#if snap.last_hop_at}<span class="faint"> · {ago(snap.last_hop_at)}</span>{/if}
      </span>
    </div>
    <div class="line">
      <span class="label">Traffic</span>
      <span class="value mono">
        {snap.metrics.tunnels} tunnels · {bytes(snap.metrics.bytes_up)} up · {bytes(snap.metrics.bytes_down)} down
        {#if snap.metrics.refused_host > 0}
          <span class="faint"> · {snap.metrics.refused_host} refused</span>
        {/if}
      </span>
    </div>
    <div class="line">
      <span class="label">Watch</span>
      <span class="value mono ellipsis" title={snap.log_path}>{snap.log_path}</span>
    </div>
  </section>

  {#if message}
    <div class="banner {messageKind}">{message}</div>
  {/if}

  <section class="actions">
    <button onclick={doctor} disabled={busy !== null}>{busy === "doctor" ? "Checking…" : "Doctor"}</button>
    <button onclick={resume} disabled={busy !== null}>{busy === "resume" ? "Sending…" : "Send continue"}</button>
    <button onclick={() => api.openDataDir()}>Data folder</button>
  </section>

  {#if checks}
    <section class="card checks">
      {#each checks as c}
        <div class="check">
          <span class="mark {c.state.toLowerCase()}"></span>
          <span class="cname">{c.name}</span>
          <span class="cdetail mono">{c.detail}</span>
        </div>
        {#if c.remedy}
          <div class="remedy">→ {c.remedy}</div>
        {/if}
      {/each}
    </section>
  {/if}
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

  .hero {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 4px 2px 6px;
  }

  .hero .dot {
    width: 10px;
    height: 10px;
  }

  .hero-text {
    min-width: 0;
  }

  .state {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.1px;
  }

  .egress {
    color: var(--dim);
    margin-top: 1px;
  }

  .hero button {
    margin-left: auto;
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
    padding: 7px 0;
    border-bottom: 1px solid var(--line-soft);
  }

  .line:last-child {
    border-bottom: 0;
  }

  .label {
    color: var(--dim);
    width: 108px;
    flex: none;
  }

  .value {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }

  .faint {
    color: var(--faint);
  }

  .actions {
    display: flex;
    gap: 8px;
  }

  .banner {
    border-radius: 8px;
    padding: 8px 12px;
    font-size: 12.5px;
    border: 1px solid var(--line);
  }

  .banner.ok {
    background: rgba(61, 220, 132, 0.08);
    border-color: rgba(61, 220, 132, 0.24);
    color: #b6f3d0;
  }

  .banner.bad {
    background: rgba(255, 95, 87, 0.08);
    border-color: rgba(255, 95, 87, 0.24);
    color: #ffc9c6;
  }

  .checks {
    padding: 8px 14px;
  }

  .check {
    display: grid;
    grid-template-columns: 12px 96px 1fr;
    align-items: center;
    gap: 8px;
    padding: 4px 0;
  }

  .mark {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }

  .mark.pass {
    background: var(--green);
  }

  .mark.fail {
    background: var(--red);
  }

  .mark.skip {
    background: var(--faint);
  }

  .cname {
    color: var(--dim);
  }

  .cdetail {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .remedy {
    color: var(--amber);
    padding-left: 20px;
    padding-bottom: 4px;
    font-size: 11.5px;
  }
</style>
