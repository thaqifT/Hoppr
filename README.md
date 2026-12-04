<img src="assets/banner.jpg" alt="Hoppr - fresh egress for OpenCode, local-only, zero telemetry" width="100%">

# Hoppr

Fresh egress for OpenCode on macOS and Windows.

Hoppr does three things and stops:

1. Routes OpenCode's outbound traffic through Cloudflare WARP.
2. Watches OpenCode's log for a free-limit wall.
3. Rotates the WARP key pair, clears the client-side lock, and sends `continue`.

No telemetry. No account. No remote config. No auto-updater. It talks to `warp-cli` and `opencode` on your machine and to Cloudflare's edge. That is the whole list.

---

## Requirements

| | |
|---|---|
| **Cloudflare WARP** | Free client, signed in, any free account. [1.1.1.1](https://1.1.1.1/) |
| **OpenCode** | 1.x, CLI or Desktop |
| **macOS** | 11 Big Sur or newer, Apple silicon or Intel |
| **Windows** | 10 or 11, x64 |

WARP must be running at least once so it is registered. Hoppr will put it into local-proxy mode itself.

## Install

Build from source:

```bash
git clone https://github.com/<you>/hoppr
cd hoppr
npm install --prefix apps/desktop
cargo tauri build --prefix apps/desktop      # or: cd apps/desktop && npx tauri build
```

Output:

- macOS: `target/release/bundle/dmg/Hoppr_0.1.0_universal.dmg`
- Windows: `target/release/bundle/nsis/Hoppr_0.1.0_x64-setup.exe`

Unsigned builds are ad-hoc signed. On macOS the first launch needs right-click → **Open**, or `xattr -dr com.apple.quarantine /Applications/Hoppr.app`.

## Use

Launch Hoppr. It starts the proxy, wires OpenCode, and sits in the tray. That is it — click **Hop now** if you want a new address immediately.

The window has three screens: **Status**, **Activity**, **Settings**. Closing the window hides it; the tray keeps working. Quit from the menu or the tray.

## Command line

The same engine, no window:

```bash
hoppr doctor          # every dependency, one line each
hoppr status          # current egress, wiring, counters
hoppr hop             # rotate now, print the new address
hoppr run             # foreground: proxy + watcher, ctrl-c to stop
hoppr wire            # point OpenCode at Hoppr
hoppr unwire          # put OpenCode back
hoppr resume          # clear the lock and send continue
```

All of them take `--json`.

## How it works

```
OpenCode (CLI + Desktop)
   │  HTTPS_PROXY=http://127.0.0.1:41987
   ▼
hoppr-core ── CONNECT allowlist ──► 127.0.0.1:40000 (WARP local proxy, MASQUE)
   │                                        │
   ├─ watch   tail opencode.log            ▼
   ├─ resume  clear drafts.sqlite      fresh IPv6 /64
   └─ egress  verify the address moved
```

`warp-cli` exposes a SOCKS5 proxy on loopback. Hoppr accepts `CONNECT`, hands the socket to WARP, and relays bytes with no TLS termination — it cannot read your traffic because it never holds a key.

When the log shows a limit, Hoppr rotates the WARP key pair (`tunnel rotate-keys` + `tunnel endpoint reset`), reconnects, verifies the egress `/64` actually changed, deletes the limit rows from OpenCode's `drafts.sqlite`, and runs `opencode run --session <id> continue` through the proxy.

Full detail in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Limits, honestly

- **WARP local-proxy mode is MASQUE only.** WireGuard does not work in proxy mode; Hoppr sets `protocol masque` for you. Full-tunnel mode still uses WireGuard.
- **Cloudflare closes idle proxy requests after 10 seconds.** Streaming responses are fine; a request that produces nothing for 10 s will be cut. This is a WARP constraint, not a Hoppr one.
- **The allowlist is on by default.** `opencode.ai`, `opencode.com`, `opencode.dev`, `models.dev`. Everything else is refused at 403 unless you turn the allowlist off in Settings.
- **No notarisation without a paid Apple Developer ID.** Ad-hoc signed builds run, but Gatekeeper asks once.

## What was removed

Hoppr is a port of [OpenHop](https://github.com/) (MIT), itself derived from Opencode Unlimited by ShadowySphinx. Every part of the original that behaved like malware was removed rather than disabled. [docs/AUDIT.md](docs/AUDIT.md) lists each one and what replaced it.

## License

MIT. See [LICENSE](LICENSE).
