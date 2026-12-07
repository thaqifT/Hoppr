<script lang="ts">
  import { api, type Settings, type Snapshot } from "./api";
  import Icon from "./Icon.svelte";

  let { snap, onSaved }: { snap: Snapshot; onSaved: () => void } = $props();

  let form = $state<Settings>({
    hoppr_proxy_port: snap.proxy_port,
    warp_proxy_port: snap.warp_proxy_port,
    hop_cooldown_secs: 75,
    auto_hop: true,
    allowlist_only: snap.allowlist_only,
    rotate_on_stale: true,
    hide_on_close: true,
    launch_at_login: false,
    chime: true,
    verify_ip: true,
    hide_limit_banner: true,
  });

  let saved = $state(false);
  let note = $state("");
  let bannerNote = $state("");
  let bannerBusy = $state(false);
  let diagCopied = $state(false);
  let diagNote = $state("");
  let commitTimer: number | undefined;

  $effect(() => {
    let alive = true;
    api.settings().then((s) => {
      if (alive) form = s;
    });
    return () => {
      alive = false;
    };
  });

  function touch() {
    saved = false;
    window.clearTimeout(commitTimer);
    commitTimer = window.setTimeout(commit, 320);
  }

  async function commit() {
    try {
      await api.save({ ...form });
      saved = true;
      note = "";
      window.setTimeout(() => (saved = false), 1600);
      onSaved();
    } catch (e) {
      note = String(e);
    }
  }

  const switches: { key: keyof Settings; title: string; sub: string }[] = [
    { key: "auto_hop", title: "Auto hop", sub: "Rotate when a free-limit wall appears in the log." },
    { key: "allowlist_only", title: "Allowlist only", sub: "Refuse anything that is not OpenCode." },
    { key: "rotate_on_stale", title: "Rotate on stale", sub: "Re-key if WARP hands back the same /64." },
    { key: "hide_on_close", title: "Close hides", sub: "Keep running in the tray when the window closes." },
    { key: "launch_at_login", title: "Launch at login", sub: "Start hidden and stay in the tray." },
    {
      key: "chime",
      title: "Sound on limit and hop",
      sub: "Two tones: one when the limit lands, one when a new address is proved.",
    },
    {
      key: "verify_ip",
      title: "Test each new address",
      sub: "Spend one small message in Hoppr’s own chat before resuming onto it.",
    },
    {
      key: "hide_limit_banner",
      title: "Hide free-limit card",
      sub: "Stop OpenCode replacing the chat box with “Free limit reached”.",
    },
  ];

  const bannerLabel: Record<string, string> = {
    patched: "Card off",
    original: "Card on",
    missing: "No app",
    refused: "Not changed",
  };

  async function toggleBanner() {
    if (bannerBusy) return;
    bannerBusy = true;
    bannerNote = "";
    const next = !form.hide_limit_banner;
    form.hide_limit_banner = next;
    touch();
    try {
      const report = await api.setLimitBanner(next);
      bannerNote = report.message;
      onSaved();
    } catch (e) {
      bannerNote = String(e);
    } finally {
      bannerBusy = false;
    }
  }

  async function toggleWire() {
    try {
      if (snap.wired) await api.unwire();
      else await api.wire();
      onSaved();
    } catch (e) {
      note = String(e);
    }
  }

  async function copyDiagnostics() {
    diagNote = "";
    try {
      const text = await api.diagnostics();
      await navigator.clipboard.writeText(text);
      diagCopied = true;
      window.setTimeout(() => (diagCopied = false), 1600);
    } catch (e) {
      diagNote = String(e);
    }
  }
</script>

<div class="card">
  <header>
    <span class="title"><span class="idx">01</span> Ports &amp; timing</span>
    <span class="saved" class:on={saved}>Saved</span>
  </header>
  <div class="pad">
    <div class="ports">
      <label class="field">
        <span class="micro">Hoppr port</span>
        <input class="in" type="number" bind:value={form.hoppr_proxy_port} oninput={touch} />
      </label>
      <label class="field">
        <span class="micro">WARP port</span>
        <input class="in" type="number" bind:value={form.warp_proxy_port} oninput={touch} />
      </label>
      <label class="field">
        <span class="micro">Hop cooldown (sec)</span>
        <input class="in" type="number" bind:value={form.hop_cooldown_secs} oninput={touch} />
      </label>
    </div>
  </div>
</div>

<div class="card">
  <header>
    <span class="title"><span class="idx">02</span> Behaviour switches</span>
  </header>
  <div class="rowset">
    {#each switches as s (s.key)}
      <div class="row">
        <div>
          <div class="lbl">
            {s.title}
            {#if s.key === "hide_limit_banner"}
              <span class="tag" class:ok={snap.banner.state === "patched"}>
                {bannerLabel[snap.banner.state] ?? snap.banner.state}
              </span>
            {/if}
          </div>
          <div class="sub">{s.sub}</div>
          {#if s.key === "hide_limit_banner" && (bannerNote || snap.banner.message)}
            <div class="hint">{bannerNote || snap.banner.message}</div>
          {/if}
        </div>
        <button
          class="sw"
          role="switch"
          aria-checked={form[s.key] === true}
          aria-label={s.title}
          disabled={s.key === "hide_limit_banner" && bannerBusy}
          onclick={() => {
            if (s.key === "hide_limit_banner") {
              toggleBanner();
              return;
            }
            (form[s.key] as boolean) = !form[s.key];
            touch();
          }}
        ></button>
      </div>
    {/each}
  </div>
</div>

<div class="card">
  <header>
    <span class="title"><span class="idx">03</span> OpenCode wiring</span>
    <span class="rowend">
      <span class="chip" class:on={snap.wired} class:off={!snap.wired}>
        <span class="dot"></span>{snap.wired ? "Wired" : "Not wired"}
      </span>
      <button class="btn sm" onclick={toggleWire}>{snap.wired ? "Unwire" : "Wire"}</button>
    </span>
  </header>
  <div class="pad">
    <div class="grid2" style="gap:12px">
      <div class="field">
        <span class="micro">Service file</span>
        <span class="inset" title={snap.wiring_path}>{snap.wiring_path}</span>
      </div>
      <div class="field">
        <span class="micro">OpenCode binary</span>
        <span class="inset" title={snap.opencode_path ?? "not found"}>
          {snap.opencode_path ?? "not found on PATH"}
        </span>
      </div>
    </div>
    {#if note}<p class="err">{note}</p>{/if}
  </div>
</div>

<div class="card">
  <header>
    <span class="title"><span class="idx">04</span> About</span>
    <span class="micro">v{snap.version} · {snap.platform === "macos" ? "macOS" : "Windows"}</span>
  </header>
  <div class="pad">
    <p class="note">
      Hoppr moves OpenCode's egress through Cloudflare WARP and rotates it when the free
      limit appears. It reads your OpenCode log and database, drives <code>warp-cli</code>,
      and writes one JSON config. No account, no server, no telemetry.
    </p>

    <div class="aboutgrid">
      <div class="field">
        <span class="micro">Data folder</span>
        <span class="inset" title={snap.data_dir}>{snap.data_dir}</span>
      </div>
      <div class="field">
        <span class="micro">Keys</span>
        <span class="keys">
          <kbd>⌘/Ctrl</kbd><kbd>1</kbd><kbd>2</kbd><kbd>3</kbd> views
          <kbd>⌘/Ctrl</kbd><kbd>,</kbd> settings
          <kbd>⌘/Ctrl</kbd><kbd>H</kbd> hop here
          <kbd>⌘/Ctrl</kbd><kbd>⇧</kbd><kbd>H</kbd> hop anywhere
        </span>
      </div>
    </div>

    <div class="links">
      <button class="btn sm" onclick={() => api.openUrl("https://github.com/thaqifT/Hoppr")}>
        Source <Icon name="external" size={11} />
      </button>
      <button class="btn sm" onclick={() => api.openUrl("https://github.com/thaqifT/Hoppr/releases")}>
        Releases <Icon name="external" size={11} />
      </button>
      <button class="btn sm" onclick={() => api.openUrl("https://developers.cloudflare.com/warp-client/")}>
        WARP docs <Icon name="external" size={11} />
      </button>
      <button class="btn sm" onclick={copyDiagnostics} title="Version, doctor results, settings and the last 200 log lines">
        {diagCopied ? "Copied" : "Copy diagnostics"}
        <Icon name={diagCopied ? "check" : "copy"} size={11} />
      </button>
    </div>
    {#if diagNote}<p class="err">{diagNote}</p>{/if}

    <p class="credit">
      MIT. Based on OpenHop by the OpenHop contributors and Opencode Unlimited by
      ShadowySphinx.
    </p>
  </div>
</div>

<style>
  .rowend { display: flex; align-items: center; gap: 8px; }
  .tag {
    margin-left: 7px;
    padding: 1px 5px;
    border: 1px solid var(--line-2);
    border-radius: 2px;
    font-family: var(--mono);
    font-size: 8.5px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--mute);
  }
  .tag.ok { color: var(--green); border-color: var(--green); }
  .hint {
    margin-top: 3px;
    font-family: var(--mono);
    font-size: 9.5px;
    line-height: 1.5;
    color: var(--faint);
  }
  .err {
    margin: 10px 0 0;
    font-family: var(--mono);
    font-size: 10.5px;
    color: var(--red);
  }
  .ports .field + .field { margin-top: 0; }
  .ports .in::-webkit-outer-spin-button,
  .ports .in::-webkit-inner-spin-button { appearance: none; margin: 0; }

  .note {
    margin: 0 0 12px;
    font-size: 11.5px;
    line-height: 1.55;
    color: var(--mute);
    max-width: 62ch;
  }
  .note code {
    font-family: var(--mono);
    font-size: 10.5px;
    background: var(--paper-2);
    border: 1px solid var(--line);
    border-radius: 2px;
    padding: 0 3px;
  }
  .aboutgrid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .keys {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--mute);
  }
  .keys kbd {
    font-family: var(--mono);
    font-size: 9px;
    color: var(--ink-soft);
    background: var(--paper-2);
    border: 1px solid var(--line-2);
    border-bottom-width: 2px;
    border-radius: 3px;
    padding: 2px 5px;
  }
  .links { display: flex; gap: 7px; margin-top: 12px; }
  .credit {
    margin: 12px 0 0;
    padding-top: 11px;
    border-top: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 9px;
    letter-spacing: 0.08em;
    line-height: 1.7;
    color: var(--faint);
    text-transform: uppercase;
  }

  @media (max-width: 700px) {
    .aboutgrid { grid-template-columns: 1fr; }
  }
</style>
