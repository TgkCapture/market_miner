#!/usr/bin/env bash
# Lists comment lines added in a diff, so each one can be justified or removed.
# Usage: scripts/comment-guard.sh [--staged | <base-ref>] [--github]
# Migrations are skipped: released ones must never be edited.
set -uo pipefail
cd "$(dirname "$0")/.."

range=(HEAD)
format=plain
for arg in "$@"; do
  case $arg in
    --staged) range=(--cached) ;;
    --github) format=github ;;
    *) range=("$arg") ;;
  esac
done

git diff -U0 --no-color "${range[@]}" -- '*.rs' '*.ts' '*.tsx' '*.js' '*.mjs' '*.css' ':!migrations/' |
  awk -v format="$format" '
    /^\+\+\+ / { file = substr($0, 7); next }
    /^@@/ { split($3, a, ","); line = substr(a[1], 2) + 0; next }
    /^\+/ {
      text = substr($0, 2)
      if (text ~ /^[ \t]*(\/\/|\/\*|\*[ \/]|\*$)/ || text ~ /[^:"'"'"'\/][ \t]\/\/[ \t]/) {
        found++
        sub(/^[ \t]+/, "", text)
        if (format == "github") printf "::warning file=%s,line=%d::Added comment: %s\n", file, line, text
        else printf "%s:%d: %s\n", file, line, text
      }
      line++
    }
    END { if (found && format == "plain") printf "\n%d added comment line(s). Keep only ones that explain a non-obvious why.\n", found }'
