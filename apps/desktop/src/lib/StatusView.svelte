<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Check, type SessionSummary, type Snapshot } from "./api";
  import Icon from "./Icon.svelte";

  let { snap, refresh }: { snap: Snapshot; refresh: () => void } = $props();

  let busy = $state(false);
  let hopping = $state(false);
  let message = $state("");
  let messageKind = $state<"ok" | "bad">("ok");
  let checks = $state<Check[] | null>(null);
  let settle = $state(false);
  let copied = $state(false);
  let picker = $state(false);
  let sessions = $state<SessionSummary[]>([]);
  let loadingSessions = $state(false);
  let sending = $state<string | null>(null);
  // Drives the hold clock. The snapshot carries the start stamp; the elapsed
  // time has to be local or it would only move when a broadcast arrived.
  let tick = $state(0);
  // Plain variable on purpose. As $state this would be a dependency of the
  // effect that writes it, and Svelte 5 tears the tree down on that cycle.
  let prevIp: string | null = null;

  // Card numbers follow reading order, not build order. The doctor card only
  // exists once a run has produced checks, and it sits above the pair below it,
  // so those two and the usage card shift down by one when it appears.
  const num = (n: number) => String(n).padStart(2, "0");
  let base = $derived(checks ? 2 : 1);

  const ip = $derived(snap.egress?.ip ?? (snap.warp_connected ? "reading…" : "no address"));
  const tunnelled = $derived(!!snap.egress?.warp);
  const colo = $derived(snap.egress?.colo ?? "—");

  $effect(() => {
    const now = ip;
    if (prevIp !== null && prevIp !== now) {
      settle = true;
      prevIp = now;
      const t = setTimeout(() => (settle = false), 540);
      return () => clearTimeout(t);
    }
    prevIp = now;
  });

  function human(n: number): string {
    if (n >= 1e9) return (n / 1e9).toFixed(1) + "B";
    if (n >= 1e6) return (n / 1e6).toFixed(1) + "M";
    if (n >= 1e3) return (n / 1e3).toFixed(1) + "K";
    return String(n);
  }

  function bytes(n: number): string {
    if (n >= 1 << 30) return (n / (1 << 30)).toFixed(1) + " GB";
    if (n >= 1 << 20) return (n / (1 << 20)).toFixed(1) + " MB";
    if (n >= 1 << 10) return (n / (1 << 10)).toFixed(1) + " KB";
    return n + " B";
  }

  function ago(ts: number): string {
    if (!ts) return "never";
    const s = Math.max(0, Math.round((Date.now() - ts) / 1000));
    if (s < 60) return s + "s ago";
    if (s < 3600) return Math.round(s / 60) + "m ago";
    if (s < 86400) return Math.round(s / 3600) + "h ago";
    return Math.round(s / 86400) + "d ago";
  }

  const lastHopLabel = $derived(
    snap.last_hop_ms ? `${(snap.last_hop_ms / 1000).toFixed(1)} S` : "NO HOPS YET",
  );

  /** Tallest hop in the strip, so the bars scale to this machine's reality. */
  const hopPeak = $derived(
    Math.max(1, ...snap.history.map((h) => h.ms)),
  );

  /** How long the current address has been the address. */
  const held = $derived.by(() => {
    tick; // dependency: the clock is the point
    if (!snap.egress_since) return "";
    const s = Math.max(0, Math.round((Date.now() - snap.egress_since) / 1000));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const sec = s % 60;
    const pad = (n: number) => String(n).padStart(2, "0");
    return h > 0 ? `${h}:${pad(m)}:${pad(sec)}` : `${pad(m)}:${pad(sec)}`;
  });

  $effect(() => {
    const t = setInterval(() => tick++, 1000);
    return () => clearInterval(t);
  });

  async function copyIp() {
    if (!snap.egress) return;
    try {
      await navigator.clipboard.writeText(snap.egress.ip);
      copied = true;
      setTimeout(() => (copied = false), 1200);
    } catch {
      /* clipboard can be refused; the address is still on screen */
    }
  }

  async function hop() {
    hopping = true;
    busy = true;
    message = "";
    try {
      const r = await api.hop();
      if (r.moved) {
        message = `Moved ${(r.before ?? "?").slice(0, 20)} → ${(r.after ?? "?").slice(0, 20)} in ${(r.ms / 1000).toFixed(1)} s.`;
        messageKind = "ok";
      } else if (!r.verified) {
        message = `Connected in ${(r.ms / 1000).toFixed(1)} s, but the address before the hop could not be read, so the move is unproven.`;
        messageKind = "bad";
      } else {
        message = `WARP handed back the same /64 after ${(r.ms / 1000).toFixed(1)} s. Press again.`;
        messageKind = "bad";
      }
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      hopping = false;
      busy = false;
      refresh();
    }
  }

  async function doctor() {
    busy = true;
    message = "";
    try {
      checks = await api.doctor();
      const bad = checks.filter((c) => c.state === "fail").length;
      message = bad ? `${bad} check${bad > 1 ? "s" : ""} failed.` : "All checks passed.";
      messageKind = bad ? "bad" : "ok";
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      busy = false;
    }
  }

  async function sendContinue(session: string | null) {
    sending = session ?? "last";
    busy = true;
    message = "";
    try {
      const r = session ? await api.resumeSession(session) : await api.resume();
      message = `Continue sent. ${r}`;
      messageKind = "ok";
      picker = false;
    } catch (e) {
      message = String(e);
      messageKind = "bad";
      picker = false;
    } finally {
      sending = null;
      busy = false;
      refresh();
    }
  }

  async function openPicker() {
    picker = true;
    loadingSessions = true;
    message = "";
    try {
      sessions = await api.recentSessions();
    } catch {
      sessions = [];
    } finally {
      loadingSessions = false;
    }
  }

  function closePicker() {
    if (!sending) picker = false;
  }

  function folder(path: string) {
    if (!path) return "unknown folder";
    const parts = path.split("/").filter(Boolean);
    return parts[parts.length - 1] ?? path;
  }

  async function wire() {
    busy = true;
    message = "";
    try {
      await api.wire();
      message = "OpenCode wired. If it was already open, its background service was restarted.";
      messageKind = "ok";
    } catch (e) {
      message = String(e);
      messageKind = "bad";
    } finally {
      busy = false;
      refresh();
    }
  }

  // ⌘H / Ctrl+H hops without hunting for the button. Only while this view is
  // mounted, so it cannot fire from behind Settings.
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && picker && !sending) {
        picker = false;
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "h") {
        e.preventDefault();
        if (!busy) hop();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

<section class="panel">
  <div class="hero-top">
    <span class="ch"><span class="dot"></span>CH. 01 <b>// EGRESS TUNNEL</b></span>
    <span class="path">
      hoppr <b>:{snap.proxy_port}</b>
      <span class="arw">──▸</span>
      <span class="chip" class:on={tunnelled} class:off={!tunnelled}>
        <span class="dot"></span>{tunnelled ? "Tunnelled" : "Direct"}
      </span>
      <span class="arw">──▸</span>
      warp <b>:{snap.warp_proxy_port}</b> {colo}
    </span>
  </div>

  <div class="wire" class:live={tunnelled} class:busy={hopping}>
    <span class="lbl">:{snap.proxy_port}</span>
    <span class="track"></span>
    <span class="lbl">:{snap.warp_proxy_port}</span>
  </div>

  <div class="hero-body">
    <div class="caprow">
      <span class="cap">Cloudflare WARP · edge IPv6</span>
      {#if held}
        <span class="held" title="How long this address has been the address">
          <span class="tickdot"></span>held {held}
        </span>
      {/if}
    </div>
    <div class="iprow">
      <div class="hero-ip" class:settling={settle}>{ip}</div>
      <button class="copy" class:done={copied} onclick={copyIp} title={copied ? "Copied" : "Copy address"} aria-label="Copy address">
        <Icon name={copied ? "check" : "copy"} size={12} />
      </button>
    </div>
    <div class="hero-foot">
      <div class="hero-meta">
        {#if tunnelled}
          SCOPE: {snap.allowlist_only ? "OPENCODE ONLY" : "ALL TRAFFIC"} · TELEMETRY: OFF
        {:else}
          <span class="warn">NOT TUNNELLED — traffic is leaving on the host address</span>
        {/if}
      </div>
      <div class="hero-actions">
        <button class="btn primary" disabled={busy} onclick={hop} title="Hop now (⌘⇧H anywhere)">
          <Icon name="hop" size={13} />
          {hopping ? "Hopping…" : "Hop now"}
        </button>
        <button class="btn ghost-dark" disabled={busy} onclick={doctor} title="Run the twelve checks">
          <Icon name="doctor" size={13} />
          Doctor
        </button>
        <button class="btn ghost-dark" disabled={busy} onclick={openPicker} title="Choose a session and send continue">
          <Icon name="send" size={13} />
          Continue
        </button>
        {#if snap.cooldown_remaining > 0}
          <span class="cool">cooling {snap.cooldown_remaining}s</span>
        {/if}
      </div>
    </div>
  </div>
</section>

{#if message}
  <div class="msg {messageKind}">{message}</div>
{/if}

{#if checks}
  <div class="card" style="margin-top:var(--s4)">
    <header>
      <span class="title"><span class="idx">01</span> Doctor</span>
      <span class="micro">{checks.filter((c) => c.state === "pass").length} of {checks.length} passing</span>
    </header>
    <div class="pad" style="padding-top:4px">
      <div class="checks">
        {#each checks as c (c.name)}
          <div class="check">
            <span class="mk {c.state.toLowerCase()}">
              <Icon
                name={c.state === "pass" ? "check" : c.state === "fail" ? "cross" : "dash"}
                size={11}
              />
            </span>
            <span class="nm">{c.name}</span>
            <span class="dt">{c.detail}</span>
            {#if c.remedy}<span class="rm">→ {c.remedy}</span>{/if}
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<div class="grid2" style="margin-top:var(--s4)">
  <div class="card">
    <header>
      <span class="title"><span class="idx">{num(base)}</span> OpenCode wiring</span>
      <span class="rowend">
        <span class="chip" class:on={snap.wired} class:off={!snap.wired}>
          <span class="dot"></span>{snap.wired ? "Wired" : "Not wired"}
        </span>
        {#if !snap.wired}
          <button
            class="btn sm"
            disabled={busy}
            onclick={wire}
            title="Point OpenCode at Hoppr through its own service.json"
          >Wire</button>
        {/if}
      </span>
    </header>
    <div class="pad">
      <div class="field">
        <span class="micro">Service config</span>
        <span class="inset" title={snap.wiring_path}>{snap.wiring_path}</span>
      </div>
      <div class="field">
        <span class="micro">OpenCode points at</span>
        <span class="inset" title={snap.wiring_url ?? "nothing"}>
          {snap.wiring_url ?? "no proxy configured"}
        </span>
      </div>
      <div class="field">
        <span class="micro">Watching log</span>
        <span class="inset" title={snap.log_path}>{snap.log_path}</span>
      </div>
      {#if !snap.opencode_found}
        <p class="miss">OpenCode was not found on PATH, so there is nothing to wire. Install it, or set HOPPR_OPENCODE_BIN.</p>
      {/if}
    </div>
  </div>

  <div class="card">
    <header>
      <span class="title"><span class="idx">{num(base + 1)}</span> Rotation counters</span>
      <span class="micro">Last hop {lastHopLabel}{snap.burnt ? ` · ${snap.burnt} burnt` : ""}</span>
    </header>
    <div class="pad">
      <div class="tiles">
        <div class="tile">
          <span class="micro">Hops</span>
          <span class="v">{snap.hops}</span>
        </div>
        <div class="tile">
          <span class="micro">Last hop</span>
          <span class="v">{ago(snap.last_hop_at)}</span>
        </div>
        <div class="tile">
          <span class="micro">Traffic</span>
          <span class="v">
            {snap.metrics.tunnels} <small>tunnels · ↑{bytes(snap.metrics.bytes_up)} ↓{bytes(snap.metrics.bytes_down)}</small>
          </span>
        </div>
        <div class="tile">
          <span class="micro">Limits seen</span>
          <span class="v">{snap.incidents}</span>
        </div>
      </div>

      <div class="field">
        <span class="micro">Last continue</span>
        {#if snap.last_resume}
          <span
            class="inset"
            class:bad={!snap.last_resume.ok}
            title={snap.last_resume.log ?? snap.last_resume.message}
          >
            {snap.last_resume.ok ? "sent" : "failed"} · {snap.last_resume.session} · {ago(
              snap.last_resume.at,
            )}{snap.last_resume.ok ? "" : ` · ${snap.last_resume.message}`}
          </span>
        {:else}
          <span class="inset">nothing sent yet</span>
        {/if}
      </div>

      <div class="hist">
        <span class="micro">Cadence</span>
        <div class="bars" role="img" aria-label="Duration of the last rotations">
          {#if snap.history.length === 0}
            {#if snap.last_hop_ms}
              <span
                class="bar solo"
                style="height:100%"
                title={`last rotation · ${(snap.last_hop_ms / 1000).toFixed(1)} s`}
              ></span>
              <span class="none">1 rotation · cadence builds as you hop</span>
            {:else}
              <span class="none">no rotations recorded yet</span>
            {/if}
          {:else}
            {#each snap.history as h, i (h.at)}
              <span
                class="bar"
                class:miss={!h.moved}
                style="height:{Math.max(12, Math.round((h.ms / hopPeak) * 100))}%; animation-delay:{i * 14}ms"
                title={`${new Date(h.at).toLocaleTimeString()} · ${(h.ms / 1000).toFixed(1)} s${h.moved ? "" : " · no move"}`}
              ></span>
            {/each}
          {/if}
        </div>
      </div>
    </div>
  </div>
</div>

{#if snap.usage}
  <div class="card" style="margin-top:var(--s4)">
    <header>
      <span class="title"><span class="idx">{num(base + 2)}</span> Token usage</span>
      <span class="micro">
        Reasoning {human(snap.usage.reasoning)} &nbsp;·&nbsp; Est. cost ${snap.usage.cost.toFixed(2)}
      </span>
    </header>
    <div class="pad">
      <p class="note">All OpenCode chats on this machine, including the helper chats it runs on its own.</p>
      <div class="usage">
        <div class="tile">
          <span class="micro">Total tokens</span>
          <span class="v big">{human(snap.usage.total)}</span>
        </div>
        <div class="tile">
          <span class="micro">Input / Output</span>
          <span class="v big">{human(snap.usage.input)} <small>/</small> {human(snap.usage.output)}</span>
        </div>
        <div class="tile">
          <span class="micro">Cache read / write</span>
          <span class="v big">{human(snap.usage.cache_read)} <small>/</small> {human(snap.usage.cache_write)}</span>
        </div>
        <div class="tile">
          <span class="micro">Chats / Projects</span>
          <span class="v big">{snap.usage.chats} <small>/</small> {snap.usage.projects}</span>
        </div>
      </div>
    </div>
  </div>
{/if}

{#if picker}
  <div
    class="scrim"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) closePicker();
    }}
  >
    <div
      class="picker"
      role="dialog"
      aria-modal="true"
      aria-label="Continue an OpenCode session"
      tabindex="-1"
    >
      <header>
        <span class="title"><span class="idx">↳</span> Send continue</span>
        <button class="x" onclick={closePicker} aria-label="Close" disabled={!!sending}>
          <Icon name="cross" size={12} />
        </button>
      </header>
      <div class="ppad">
        <button class="session last" disabled={!!sending} onclick={() => sendContinue(null)}>
          <span class="stitle">Last session in the log</span>
          <span class="smeta">The session OpenCode wrote most recently</span>
        </button>

        {#if loadingSessions}
          <p class="pnote">Reading OpenCode's own session database…</p>
        {:else if sessions.length === 0}
          <p class="pnote">
            No sessions found in OpenCode's database. The last-session option still uses the log.
          </p>
        {:else}
          {#each sessions as s (s.id)}
            <button class="session" disabled={!!sending} onclick={() => sendContinue(s.id)}>
              <span class="stitle">{s.title}</span>
              <span class="smeta">
                {folder(s.directory)} · {ago(s.updated_at)}{s.model ? ` · ${s.model}` : ""}
              </span>
            </button>
          {/each}
        {/if}

        {#if sending}
          <p class="pnote">Sending continue to {sending === "last" ? "the last session" : "session"}… this can take a moment.</p>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .note {
    margin: 0 0 11px;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--mute);
  }

  /* Hero: the address gets the whole width, controls sit under it. Sharing a
     row with three buttons is what made a 26-character IPv6 wrap. */
  .hero-body { display: block; padding: var(--s4); }

  .caprow { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .cap {
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: #8e897d;
  }
  .held {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.13em;
    text-transform: uppercase;
    color: #8e897d;
    font-variant-numeric: tabular-nums;
  }
  .tickdot {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--accent);
    animation: breathe 2.4s ease-in-out infinite;
  }

  .iprow { display: flex; align-items: center; gap: var(--s3); margin: var(--s2) 0 var(--s3); }
  .hero-ip { flex: 1; min-width: 0; margin: 0; }

  .copy {
    flex: 0 0 auto;
    display: grid;
    place-items: center;
    width: 26px;
    height: 24px;
    color: #b6b1a4;
    background: transparent;
    border: 1px solid rgba(255, 255, 255, 0.22);
    border-radius: 3px;
    padding: 0;
    cursor: pointer;
    transition: color 120ms var(--ease), border-color 120ms var(--ease), background 120ms var(--ease);
  }
  .copy:hover { color: #f4f3ee; border-color: rgba(255, 255, 255, 0.5); background: rgba(255, 255, 255, 0.06); }
  .copy.done { color: #86e0ae; border-color: rgba(78, 201, 138, 0.55); }
  .copy:active { transform: var(--press); }

  .hero-foot { display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
  .hero-actions { display: flex; align-items: center; gap: var(--s2); }
  .cool {
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: #8e897d;
    padding-left: 2px;
  }

  /* Chips sitting on the black hero: paper chips glare there. */
  .panel :global(.chip) {
    background: rgba(255, 255, 255, 0.06);
    border-color: rgba(255, 255, 255, 0.26);
    color: #d8d4c8;
  }
  .panel :global(.chip.on) {
    border-color: rgba(78, 201, 138, 0.55);
    color: #86e0ae;
  }
  .panel :global(.chip.on .dot) { background: #4ec98a; }
  .panel :global(.chip.off) {
    border-color: rgba(229, 86, 74, 0.5);
    color: #f09a8f;
  }
  .panel :global(.chip.off .dot) { background: #e5564a; }

  /* Hop cadence: bar height is duration, colour is whether the address moved. */
  .hist { margin-top: var(--s3); }
  .hist .micro { display: block; margin-bottom: var(--s1); }
  .bars {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 30px;
    padding: 0 1px;
    border-bottom: 1px solid var(--line-2);
  }
  .bar {
    flex: 1 1 0;
    max-width: 9px;
    background: var(--accent);
    border-radius: 1px 1px 0 0;
    opacity: 0.85;
    transform-origin: bottom;
    animation: grow 340ms var(--ease) both;
  }
  .bar.miss { background: var(--line-2); }
  .bar.solo { flex: 0 0 9px; }
  .bars .none {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: 9.5px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--faint);
    padding: 0 0 4px 8px;
    align-self: flex-end;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .usage {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 1px;
    background: var(--line);
    border: 1px solid var(--line);
    border-radius: 3px;
    overflow: hidden;
  }
  .usage .tile { padding: var(--s3); }
  .usage .v.big { font-size: 21px; letter-spacing: -0.03em; }
  .usage .v.big small { font-size: 13px; color: var(--faint); padding: 0 2px; }

  .rowend { display: flex; align-items: center; gap: 8px; }

  /* Session picker. A sheet, not a browser popup: one list, one choice. */
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    place-items: center;
    padding: var(--s6);
    background: rgba(19, 18, 16, 0.46);
    backdrop-filter: blur(2px);
    animation: fadein 120ms var(--ease);
  }
  .picker {
    width: min(560px, 100%);
    max-height: min(70vh, 560px);
    display: flex;
    flex-direction: column;
    background: var(--paper);
    border: 1px solid var(--line-2);
    border-radius: var(--r);
    box-shadow: 0 22px 60px rgba(19, 18, 16, 0.28);
    animation: rise 160ms var(--ease);
    overflow: hidden;
  }
  .picker header {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 11px var(--s4);
    border-bottom: 1px solid var(--line);
  }
  .picker .title { font-size: 12px; font-weight: 700; letter-spacing: 0.01em; }
  .picker .idx {
    font-family: var(--mono);
    font-size: 9.5px;
    color: var(--accent);
    padding-right: 5px;
  }
  .picker .x {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    color: var(--mute);
    background: transparent;
    border: 1px solid transparent;
    border-radius: 3px;
    cursor: pointer;
  }
  .picker .x:hover { color: var(--ink); border-color: var(--line-2); background: var(--paper-2); }
  .ppad { overflow-y: auto; padding: var(--s2); }
  .session {
    display: block;
    width: 100%;
    text-align: left;
    padding: 9px 11px;
    border: 0;
    border-radius: 3px;
    background: transparent;
    color: inherit;
    cursor: pointer;
    transition: background 100ms var(--ease);
  }
  .session:hover:not(:disabled) { background: var(--paper-2); }
  .session:disabled { opacity: 0.55; cursor: default; }
  .session.last { border-bottom: 1px solid var(--line); border-radius: 0; margin-bottom: 4px; }
  .stitle {
    display: block;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .smeta {
    display: block;
    margin-top: 2px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.06em;
    color: var(--mute);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pnote {
    margin: 6px 11px 8px;
    font-family: var(--mono);
    font-size: 9.5px;
    line-height: 1.6;
    letter-spacing: 0.05em;
    color: var(--mute);
  }
  @keyframes fadein { from { opacity: 0; } to { opacity: 1; } }
  @keyframes rise { from { opacity: 0; transform: translateY(6px) scale(0.99); } to { opacity: 1; transform: none; } }

  @media (max-width: 700px) {
    .usage { grid-template-columns: 1fr 1fr; }
    .grid2 { grid-template-columns: 1fr; }
  }
</style>
