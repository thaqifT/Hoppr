# Contributing

Hoppr is small on purpose: one core crate, two thin shells over it. Keep it that
way.

## Before you start

| | |
|---|---|
| Rust | stable, 1.77 or newer (`rustup default stable`) |
| Node | 20 or newer; CI uses 22 |
| `warp-cli` | Cloudflare WARP, signed in — needed to exercise a hop |
| `tauri-cli` | `cargo install tauri-cli --version "^2" --locked` — only for bundling |

You can build and test the whole workspace without WARP. You cannot verify a
hop without it, and a hop that has not been run is not a hop that works.

## Layout

```
crates/hoppr-core        the engine — proxy, SOCKS5, WARP control, watcher, resume
crates/hoppr-cli         `hoppr`, the same engine with no window
apps/desktop             Tauri 2 shell — window, tray, menu, IPC
apps/desktop/src         Svelte 5 + TypeScript, compiled to static assets
docs/                    architecture, audit, design
```

`hoppr-core` has no UI dependency and no knowledge of Tauri. Both shells call
it. If you find yourself putting logic in `apps/desktop/src-tauri`, it probably
belongs in the core, where the CLI can use it too.

## The three commands

```bash
cargo test --workspace                  # unit tests, every crate
cargo build --release -p hoppr-desktop  # the app binary
cd apps/desktop && npm run build        # the frontend bundle
```

The release build embeds the frontend, so `apps/desktop/dist` must exist before
`cargo build` or `tauri::generate_context!` fails at compile time. `npm run
build` first, every time.

For an installer rather than a binary:

```bash
cd apps/desktop && npm ci && cargo tauri build
```

### Windows: npm and the execution policy

If PowerShell refuses the `npm.ps1` shim (`running scripts is disabled on this
system`), run npm through the command shell:

```powershell
cmd /c npm ci
cmd /c npm run build
```

Do not change the machine-wide execution policy to work around it.

## What CI enforces

`.github/workflows/ci.yml` runs on `macos-latest`, `windows-latest` and
`ubuntu-22.04`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

A separate job builds the frontend and fails if `dist` exceeds 512 kB. Run the
first three locally before you open a pull request; a red CI run costs more than
the minute it takes to check.

## Rules

- **Nothing adds telemetry.** No analytics, no crash reporting, no update check,
  no remote config, no "anonymous usage". There is no Hoppr-owned server.
- **Nothing adds a network call outside localhost.** The only outbound hosts in
  the source are Cloudflare's `cdn-cgi/trace` and `api64.ipify.org`, used once
  per hop to prove the egress moved. A new host needs a very good reason and a
  line in `SECURITY.md`.
- **No direct fallback.** `proxy.rs` must never connect to a destination itself.
  If WARP is down, the request fails. A leak is worse than an error.
- **Never touch another app's bundle.** The one file Hoppr writes outside its own
  data directory is `~/.config/opencode/service.json`, and it backs that up
  first.
- **`cfg(target_os)` lives in `paths.rs`, `warp.rs` and the window builder.** If
  it appears anywhere else, the platform logic has leaked.
- **Bounded loops over outside data.** Log lines, headers, SOCKS5 replies and
  SQLite rows all have caps. A corrupted length is a refused request, never a
  hang.
- **No new dependency without a reason.** The tree is deliberately short:
  `tokio`, `hyper`, `rustls`, `rusqlite`, `reqwest`, `serde`, `tracing`, `tauri`.
- **UI changes follow `docs/DESIGN.md`.** Palette, type and the one authored
  motion are already decided.

## Commits

Lowercase, colon-prefixed, one scope:

```
core: refuse a CONNECT with a host header
desktop: keep the hop button disabled while a hop is in flight
docs: add the design system note
ci: build the frontend before cargo
```

## Licence

MIT. By opening a pull request you agree your contribution is MIT, the same as
the rest of the project. Hoppr is derived from OpenHop (MIT) and Opencode
Unlimited by ShadowySphinx — that attribution stays.
