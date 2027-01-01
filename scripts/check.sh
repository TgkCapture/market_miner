#!/usr/bin/env bash
# Usage: scripts/check.sh [all|changed|rust|web]...
#   all      every check (default)
#   changed  only the areas touched since the merge base with origin/master
#   rust     cargo fmt, clippy and tests (native cargo, or Docker when cargo is missing)
#   web      dashboard typecheck, tests and build
set -uo pipefail
cd "$(dirname "$0")/.."

[ -f .env ] && set -a && . ./.env && set +a
export DATABASE_URL="${DATABASE_URL:-postgres://market_miner:market_miner@localhost:5433/market_miner}"
[ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"

red=$'\e[31m' green=$'\e[32m' dim=$'\e[2m' reset=$'\e[0m'
log=$(mktemp)
trap 'rm -f "$log"' EXIT
failed=()

step() {
  local name=$1
  shift
  printf '%s %s ' "${dim}•${reset}" "$name"
  local start=$SECONDS
  if "$@" >"$log" 2>&1; then
    printf '%s (%ss)\n' "${green}ok${reset}" $((SECONDS - start))
  else
    printf '%s\n' "${red}FAILED${reset}"
    tail -n 60 "$log" | sed 's/^/    /'
    failed+=("$name")
    return 1
  fi
}

changed_areas() {
  local base
  base=$(git merge-base HEAD origin/master 2>/dev/null || git rev-parse HEAD)
  { git diff --name-only "$base"; git ls-files --others --exclude-standard; } | awk '
    /^(src|tests|migrations)\/|^Cargo\.(toml|lock)$|^rust-toolchain\.toml$/ { rust = 1 }
    /^web\// { web = 1 }
    END { if (rust) print "rust"; if (web) print "web" }'
}

database_up() {
  local hostport=${DATABASE_URL#*@}
  hostport=${hostport%%/*}
  local host=${hostport%%:*} port=${hostport##*:}
  [ "$port" = "$hostport" ] && port=5432
  (exec 3<>"/dev/tcp/$host/$port") 2>/dev/null
}

ensure_database() {
  database_up && return 0
  command -v docker >/dev/null && docker compose up -d --wait db >/dev/null 2>&1
  database_up || { echo "Postgres is not reachable at $DATABASE_URL. Start it with: docker compose up -d db"; return 1; }
}

check_rust() {
  if ! command -v cargo >/dev/null; then
    step "rust (docker)" docker compose --profile dev run --rm test
    return
  fi
  step "cargo fmt" cargo fmt --check
  step "cargo clippy" cargo clippy --all-targets --locked -- -D warnings
  step "postgres" ensure_database && step "cargo test" cargo test --locked
}

check_web() {
  [ -d web/node_modules ] || step "npm ci" npm --prefix web ci
  step "web typecheck" npm --prefix web run typecheck
  step "web test" npm --prefix web test
  step "web build" npm --prefix web run build
}

areas=()
for arg in "${@:-all}"; do
  case $arg in
    all) areas+=(rust web) ;;
    changed) mapfile -t -O "${#areas[@]}" areas < <(changed_areas) ;;
    rust | web) areas+=("$arg") ;;
    *) echo "unknown area: $arg (use all, changed, rust or web)" >&2; exit 2 ;;
  esac
done

if [ ${#areas[@]} -eq 0 ]; then
  echo "nothing to check"
  exit 0
fi

for area in $(printf '%s\n' "${areas[@]}" | sort -u); do
  "check_$area"
done

if [ ${#failed[@]} -gt 0 ]; then
  echo "${red}failed:${reset} ${failed[*]}"
  exit 1
fi
echo "${green}all checks passed${reset}"
