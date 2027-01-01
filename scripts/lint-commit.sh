#!/usr/bin/env bash
# Checks commit messages against Conventional Commits and this project's scopes.
# Usage: scripts/lint-commit.sh <message-file>
#        scripts/lint-commit.sh -            (message on stdin, e.g. a PR title)
#        scripts/lint-commit.sh --range A..B
set -uo pipefail

TYPES="feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert"
SCOPES="server|scraper|db|api|market|config|web|docker|ci|deps|docs|factory|release"
MAX_HEADER=72

lint() {
  local msg header errors=()
  msg=$(printf '%s\n' "$1" | sed '/^#/d')
  header=$(printf '%s\n' "$msg" | head -n 1)

  [[ $header =~ ^(Merge|Revert\ \") ]] && return 0
  [[ $header =~ ^(fixup|squash|amend)! ]] && return 0

  if [[ ! $header =~ ^($TYPES)(\(([a-z0-9-]+)\))?(!)?:\ (.+)$ ]]; then
    errors+=("header must look like 'type(scope): summary' with type one of: ${TYPES//|/, }")
  else
    local scope=${BASH_REMATCH[3]} subject=${BASH_REMATCH[5]}
    [[ -n $scope && ! $scope =~ ^($SCOPES)$ ]] && errors+=("unknown scope '$scope'; use one of: ${SCOPES//|/, }")
    [[ $subject =~ ^[A-Z][a-z] ]] && errors+=("summary should start lowercase")
    [[ $subject == *. ]] && errors+=("summary should not end with a period")
  fi
  ((${#header} > MAX_HEADER)) && errors+=("header is ${#header} characters; keep it to $MAX_HEADER")
  local second
  second=$(printf '%s\n' "$msg" | sed -n 2p)
  [[ -n $second ]] && errors+=("leave a blank line between the header and the body")

  if ((${#errors[@]})); then
    echo "✗ $header"
    printf '    %s\n' "${errors[@]}"
    return 1
  fi
}

status=0
case ${1:-} in
  --range)
    for sha in $(git rev-list --no-merges "$2"); do
      lint "$(git log -1 --format=%B "$sha")" || status=1
    done
    ;;
  -) lint "$(cat)" || status=1 ;;
  "") echo "usage: $0 <message-file> | - | --range A..B" >&2; exit 2 ;;
  *) lint "$(cat "$1")" || status=1 ;;
esac

if ((status)); then
  echo
  echo "See CLAUDE.md, \"Commits\". Example: fix(scraper): handle missing footer timestamp"
fi
exit $status
