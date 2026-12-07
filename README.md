<img src="assets/banner.jpg" alt="Hoppr — fresh egress for OpenCode" width="100%">

<p align="center">
  <a href="LICENSE"><img alt="licence: MIT" src="https://img.shields.io/badge/licence-MIT-f2661b?style=flat-square&amp;labelColor=131210"></a>
  <img alt="platform: macOS + Windows" src="https://img.shields.io/badge/platform-macOS%20%2B%20Windows-f2661b?style=flat-square&amp;labelColor=131210">
  <img alt="built with Rust and Tauri 2" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%202-f2661b?style=flat-square&amp;labelColor=131210">
  <a href="https://github.com/thaqifT/Hoppr/releases"><img alt="release: v0.2.0-beta.5" src="https://img.shields.io/badge/release-v0.2.0--beta.5-f2661b?style=flat-square&amp;labelColor=131210"></a>
</p>

<p align="center">
  <a href="https://github.com/thaqifT/Hoppr/releases">Releases</a> &nbsp;·&nbsp;
  <a href="docs/ARCHITECTURE.md">Architecture</a> &nbsp;·&nbsp;
  <a href="docs/AUDIT.md">Audit</a> &nbsp;·&nbsp;
  <a href="docs/DESIGN.md">Design</a> &nbsp;·&nbsp;
  <a href="SECURITY.md">Security</a> &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

**Hoppr** is a desktop app for macOS and Windows that moves OpenCode's egress through Cloudflare WARP, watches for the free-limit wall, and rotates the tunnel when it lands. New IPv6 `/64`, then `continue` through it. It talks to `warp-cli` and `opencode` on loopback, and to nothing else.

<p align="center">
  <img src="assets/ui-status.png" width="760" alt="Hoppr status view: the current WARP IPv6 address, hop controls, OpenCode wiring state, rotation counters and token usage">
</p>

## What it does

Five steps, in this order. Nothing else runs.

| | Step | Mechanism |
|---|---|---|
| **01** | Watch | Tails `opencode.log` by byte offset with truncation detection. The free-limit line is also the line that names the session, so both are read from it. |
| **02** | Detect | A free-limit line is the trigger. Auto-hop is on by default, with a 75 s cooldown between rotations. Chats already stuck when Hoppr starts are picked up too. |
| **03** | Rotate | `warp-cli tunnel rotate-keys`, endpoint reset, disconnect, reconnect — 45 s ceiling, then poll until WARP reports connected and egress answers. |
| **04** | Verify | Re-probes the address and compares the `/64`. Same prefix means the hop failed, and it rotates again - up to six passes. A prefix already known to be out of quota is rotated off instead of accepted. "Connected" is never mistaken for "moved". |
| **05** | Resume | `opencode run --session <id> continue` through the new address, using the CLI the desktop app itself stages. The documented CLI path - no synthetic keystrokes, and no database edits. |

The hop itself, exactly as it runs:

```
probe egress through WARP              → before
warp-cli protocol set masque
warp-cli proxy port 40000
warp-cli mode proxy
warp-cli tunnel rotate-keys            → new key pair, same registration
warp-cli tunnel endpoint reset
warp-cli disconnect  ·  sleep 800 ms  ·  warp-cli connect
poll: status == Connected && egress reachable
compare /64                            → unchanged? rotate again, 3 passes max
bump epoch                             → every live tunnel closes
persist                                → hops += 1
```

The epoch is a `tokio::sync::watch<u64>`. Every relay task holds a receiver and drops both sockets when it fires, so a tunnel opened on the old `/64` cannot outlive the hop. One channel, not a registry of sockets with a lifetime problem.

## Why it exists

OpenCode's free tier stops when the service decides this client has had enough. That check runs against the connection the request arrives on — an address, not a password. Hoppr changes the address: it rotates the WARP key pair, reconnects, and refuses to report success until the `/64` has actually moved.

That is the whole trick, and it has a ceiling. If a limit is attached to your **account** — a plan quota, a billing state, an organisation policy — a new egress address does not touch it, and Hoppr will not pretend otherwise. A hop that lands on the same prefix is reported as a failed hop, in the window and on the command line. Hoppr rotates egress. It does not defeat account-level quotas.

## Install

| | |
|---|---|
| **Cloudflare WARP** | Free client, signed in, any free account. [1.1.1.1](https://1.1.1.1/) |
| **OpenCode** | 1.x, CLI or Desktop |
| **macOS** | 11 Big Sur or newer, Apple silicon (arm64) |
| **Windows** | 10 or 11, x64 |

WARP must have run at least once so it is registered. Hoppr puts it into local-proxy mode itself.

### macOS

Download `Hoppr_*_aarch64.dmg` from [Releases](https://github.com/thaqifT/Hoppr/releases), open it, drag **Hoppr** to Applications. The build is arm64 only; Intel Macs are not supported.

The build is ad-hoc signed, not notarised — there is no paid Apple Developer ID behind it — so Gatekeeper refuses the first launch. Either:

- Right-click **Hoppr** in Applications → **Open** → **Open** again, or
- `xattr -dr com.apple.quarantine /Applications/Hoppr.app`

### Windows

Run `Hoppr_0.1.0_x64-setup.exe`. Per-user install, no administrator prompt. Requires Cloudflare WARP for Windows.

### Verify the download

Each release attaches `SHA256SUMS-macos.txt` and `SHA256SUMS-windows.txt`.

```bash
shasum -a 256 -c SHA256SUMS-macos.txt
```

```powershell
Get-FileHash .\Hoppr_0.1.0_x64-setup.exe -Algorithm SHA256
```

### From source

Clone and run — no DMG, no signing, no notarisation. This is the path to use on
a Mac you are testing on.

```bash
git clone https://github.com/thaqifT/Hoppr
cd Hoppr
```

macOS needs a compiler and two toolchains first:

```bash
xcode-select --install                  # Command Line Tools; skip if already there
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
brew install node                      # or any Node 20+
```

Then:

```bash
./scripts/run-mac.sh
```

That script checks the four things that make a first build fail unreadably —
Command Line Tools, Rust, Node, and WARP on a mode that can rotate — prints a
remedy for whichever is missing, then runs `npm ci` once and starts
`tauri dev`. The window opens on its own when the Rust side finishes: a few
minutes the first time, seconds after.

Doing it by hand is the same thing:

```bash
cd apps/desktop
npm ci
npx -y @tauri-apps/cli@2 dev
```

`npm ci` is a lockfile install, so it takes the exact versions CI uses.

Building a `.dmg` instead:

```bash
cd apps/desktop
npx -y @tauri-apps/cli@2 build          # dmg + app on macOS, nsis on Windows
```

Two things a dev build does differently, and both are expected:

- **It is not sandboxed and not signed.** It runs, it embeds, it talks to
  `warp-cli`. There is nothing to bypass.
- **Notifications may not appear.** macOS only shows banners for apps it has
  registered from a real bundle; a binary started by `cargo` usually does not.
  The sound is not affected, which is why it exists: `cargo run -p hoppr-cli --
  tone hop` and `... -- tone limit` play the exact two tones Hoppr uses.

### Development against another proxy

If something else already owns OpenCode's traffic (OpenHop on `41987`, say) and
you want Hoppr to stay off it while you work:

```bash
hoppr wire 41987     # point OpenCode back at the everyday proxy
hoppr wire           # point it at Hoppr again
hoppr unwire         # restore the file Hoppr found the first time
```

`hoppr wire` with no argument uses Hoppr's own port. OpenCode has to be
restarted for any of it to take effect — it reads `service.json` once at
launch.

The CLI is the same engine with no window:

```bash
cargo build --release -p hoppr-cli        # target/release/hoppr
```

## The app

Three views. Closing the window hides it; the tray keeps working.

<p align="center">
  <img src="assets/ui-activity.png" width="49%" alt="Hoppr activity view: a live tail of the local log, free-limit hits highlighted in orange">
  <img src="assets/ui-settings.png" width="49%" alt="Hoppr settings view: ports and timing, allowlist-only, auto-hop, autostart and tray behaviour">
</p>

**Status** is the instrument panel: the current edge address, the hop button, the wiring state, rotation counters and cadence, and token usage read out of OpenCode's own database — read-only, never uploaded. **Continue** opens a picker of the most recent OpenCode sessions, read from the same database, so a nudge goes to the conversation you meant. **Activity** has two modes: the live log with limit hits highlighted, and a local history of limits, hops, continues and errors with success rate and average hop time. **Settings** holds the ports, the allowlist switch, auto-hop, and whether the close button hides or quits; **Copy diagnostics** puts a local report on the clipboard for bug reports.

Hoppr sends native notifications when a free limit lands, a hop moves (or does not), WARP drops and OpenCode loses its wiring, so the tray app can stay closed until something needs you.

`⌘1` / `⌘2` / `⌘3` switch views (`Ctrl` on Windows), `⌘,` opens Settings. `⌘⇧H` hops from anywhere, even while OpenCode is focused; `⌘H` hops from the Status view.

## Command line

The same core, no window. `status`, `doctor` and `hop` take `--json`.

| Command | What it does |
|---|---|
| `hoppr run` | Start the proxy and the watcher in the foreground. Wires OpenCode unless `--no-wire`. |
| `hoppr status` | One screen: WARP state, egress address, wiring, counters. |
| `hoppr hop` | Rotate now, print the address before and after, and the time it took. |
| `hoppr doctor` | Fourteen checks, one line each, with a remedy on the line below any failure. |
| `hoppr wire [port\|url]` | Point OpenCode at Hoppr, or at another local proxy when a port is given. |
| `hoppr unwire` | Restore `service.json` byte for byte. |
| `hoppr resume` | Send `continue`, optionally for one session id. |
| `hoppr tone [hop\|limit]` | Play the two sounds the watcher uses, so a silent machine can be checked. |

## Safety and limits

### By design

- **Local only.** The proxy binds `127.0.0.1:41988` and never `0.0.0.0`. It is not reachable from your LAN or the internet. No remote control channel, no API key.
- **Zero telemetry.** No analytics, no update check, no crash reporting, no remote config. There is no Hoppr-owned server to send anything to.
- **Two child processes, both local:** `warp-cli` and `opencode`. The only outbound hosts in the source are Cloudflare's `cdn-cgi/trace` and `api64.ipify.org`, used once per hop to prove the address moved.
- **Allowlist on by default.** `opencode.ai`, `opencode.com`, `opencode.dev`, `models.dev`. Everything else is refused at 403 unless you turn the allowlist off in Settings.
- **Never touches credentials.** No keychain, no tokens, no auth files. The only file written outside Hoppr's own folder is `~/.config/opencode/service.json`, and it is backed up before the first write.
- **No direct fallback.** If WARP is down, the request fails. Hoppr has no code path that connects to a destination itself, so it cannot leak your real address by falling back.

### Limits, honestly

- **WARP proxy mode is MASQUE only.** WireGuard does not work in proxy mode; Hoppr sets `protocol masque` for you.
- **Cloudflare closes idle proxy requests after 10 seconds.** Streaming is fine; a request that produces nothing for 10 s is cut. That is a WARP constraint, not a Hoppr one.
- **The free-limit card switch needs OpenCode closed.** It rewrites one expression in OpenCode's `app.asar`, and an app cannot have its own archive rewritten underneath it. Turn the switch on, quit OpenCode, restart Hoppr: it applies at start-up, once. The same switch puts the original bytes back.
- **Not notarised.** Ad-hoc signed builds run, but Gatekeeper asks once.

`docs/AUDIT.md` lists everything removed from the upstream project and what replaced it, and gives you the greps to check the claims above yourself.

## Attribution

Hoppr is a port of **OpenHop** by the OpenHop contributors (MIT), itself derived from **Opencode Unlimited** by **ShadowySphinx**. Every part of the original that behaved like malware was removed rather than disabled — `docs/AUDIT.md` records each one.

## Licence

MIT. See [LICENSE](LICENSE).
