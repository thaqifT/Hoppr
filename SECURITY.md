# Security

## What Hoppr does on the network

Hoppr is a local proxy. It is worth being exact about what that means, because
"proxy" is the word every piece of malware uses to excuse itself.

**Inbound.** Hoppr listens on `127.0.0.1` only — never `0.0.0.0`. The socket is
not reachable from your network, your LAN, or the internet. There is no remote
control channel, no API key, no phone-home loop.

**Outbound.** The complete list:

| Destination | When | Why |
|---|---|---|
| `127.0.0.1:40000` | every relayed connection | Cloudflare WARP's local proxy |
| Cloudflare `cdn-cgi/trace` + `api64.ipify.org` | once per hop | prove the egress address actually changed |
| `warp-cli` (a local process) | hops, status | WARP's own CLI |
| `opencode` (a local process) | on a detected limit | send `continue` |

That is the whole list. There is no telemetry, no analytics, no update check,
no crash reporting, no advertising, and no remote configuration. The application
does not contain an HTTP client pointed at a Hoppr-owned server, because there
is no Hoppr-owned server.

## What Hoppr writes to disk

| Path | Contents |
|---|---|
| `~/Library/Application Support/Hoppr/state.json` (macOS) | settings and hop counters |
| `%LOCALAPPDATA%\Hoppr\state.json` (Windows) | the same |
| `…/Hoppr/logs/hoppr.log` | local log, rotated at 5 MB |
| `…/Hoppr/service-backup/` | a copy of OpenCode's `service.json` taken before wiring |

Nothing else. Hoppr does not install a scheduled task, does not add itself to
`PATH`, does not create a firewall rule, does not write a launch daemon, does
not patch another application's bundle, and does not copy itself anywhere.

## What Hoppr changes outside its own folder

Exactly one file: OpenCode's `service.json`, and only when you press **Wire**.

- macOS / Linux: `~/.config/opencode/service.json`
- Windows: `%USERPROFILE%\.config\opencode\service.json`

It merges six proxy environment variables into the `env` object. The original
file is backed up first; **Unwire** restores it byte for byte. No other key in
that file is touched.

## Privileges

Hoppr runs as your user. It does not request root, does not install a helper
tool, does not use a privileged daemon, and does not load a kernel extension.
`warp-cli` is the only component that talks to WARP's system daemon, and it does
so with the permissions it already had.

## Supply chain

The dependency tree is deliberately small: `tokio`, `hyper`, `rustls`,
`rusqlite`, `reqwest`, `serde`, `tracing`, `tauri`. The SQLite build is bundled
and compiled from source, not linked against a system library. Lockfile is
committed; builds are reproducible from `Cargo.lock`.

## Reporting

Open an issue, or if it is sensitive, use GitHub's private vulnerability
reporting. Please include the Hoppr version (`hoppr version`), the OS, and the
output of `hoppr doctor --json`.
