#!/usr/bin/env bash
# Run Hoppr from a clone on macOS.
#
# `npx tauri dev` does the building; this only checks the things that make the
# first build fail in a way nobody can read: missing Command Line Tools, no
# Rust, an old Node, and Cloudflare WARP on the wrong mode. Each check prints a
# remedy on the failed line, then the script stops so the error is the last
# thing on screen instead of scrolling away under a build log.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

say()  { printf '%s %s\n' "$1" "$2"; }
ok()   { say "ok  " "$1"; }
fail() {
  say "FAIL" "$1"
  if [ -n "${2:-}" ]; then say "    " "→ $2"; fi
  exit 1
}

# 1. Command Line Tools. Tauri links against the system SDK.
if xcode-select -p >/dev/null 2>&1; then
  ok "Command Line Tools ($(xcode-select -p))"
else
  fail "Command Line Tools missing" "xcode-select --install"
fi

# 2. Rust.
if command -v cargo >/dev/null 2>&1; then
  ok "cargo $(cargo --version | awk '{print $2}')"
else
  fail "cargo missing" "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
fi

# 3. Node and npm.
if command -v npm >/dev/null 2>&1; then
  node_major="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)"
  if [ "$node_major" -ge 20 ]; then
    ok "node $(node -v)"
  else
    fail "node $(node -v) is older than 20" "brew install node"
  fi
else
  fail "npm missing" "brew install node"
fi

# 4. Cloudflare WARP, and whether the daemon answers.
warp=""
for p in "/Applications/Cloudflare WARP.app/Contents/Resources/warp-cli" \
         "/usr/local/bin/warp-cli" \
         "/opt/homebrew/bin/warp-cli"; do
  [ -x "$p" ] && warp="$p" && break
done
if [ -z "$warp" ] && command -v warp-cli >/dev/null 2>&1; then
  warp="$(command -v warp-cli)"
fi
if [ -z "$warp" ]; then
  fail "warp-cli missing" "install Cloudflare WARP from https://1.1.1.1/"
fi
ok "warp-cli ($warp)"

if "$warp" -j status >/dev/null 2>&1 || "$warp" status >/dev/null 2>&1; then
  ok "warp daemon answers"
else
  fail "warp daemon does not answer" "open Cloudflare WARP once and sign in"
fi

# 5. The two commands a hop cannot work without. Asked with `--help` on
#    purpose: `tunnel rotate-keys` would actually rotate the keys.
if "$warp" tunnel --help 2>&1 | grep -q "rotate-keys"; then
  ok "warp rotation commands available"
else
  fail "this warp-cli has no 'tunnel rotate-keys'" "update Cloudflare WARP — hops cannot move the address without it"
fi

# 6. Dependencies.
if [ -d "$root/apps/desktop/node_modules" ]; then
  ok "node_modules present"
else
  say "  .." "npm ci in apps/desktop (first run only)"
  (cd "$root/apps/desktop" && npm ci)
fi

printf '\n%s\n' "starting Hoppr — the window opens when the Rust side finishes"
cd "$root/apps/desktop"
exec npx -y @tauri-apps/cli@2 dev
