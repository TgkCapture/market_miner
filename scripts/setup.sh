#!/usr/bin/env bash
# One-time setup for a fresh clone: git hooks, .env, and a report of missing tools.
set -uo pipefail
cd "$(dirname "$0")/.."
[ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"

git config core.hooksPath .githooks
echo "git hooks: .githooks"

[ -f .env ] || { cp .env.example .env && echo "created .env from .env.example"; }

for tool in cargo docker node gh; do
  if command -v "$tool" >/dev/null; then
    echo "$tool: found"
  else
    echo "$tool: missing"
  fi
done
command -v cargo >/dev/null || echo "Without cargo, scripts/check.sh runs the Rust checks in Docker."
