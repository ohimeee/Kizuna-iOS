#!/usr/bin/env bash
# Medians per app, version, test and metric from results.csv, as a Markdown table.
# Usage: scoreboard.sh [filter text, e.g. a date like 2026-12-10]
DIR="$(cd "$(dirname "$0")" && pwd)"; F="${1:-}"
awk -F, -v f="$F" 'NR>1 && (f=="" || index($0,f)) { k=$5" | "$6" | "$3" "$4; v[k]=v[k]" "$7; n[k]++ }
  END { for (k in v) { m=split(v[k],a," "); asort(a); med=(m%2)? a[(m+1)/2] : (a[m/2]+a[m/2+1])/2; printf "| %s | %s | %d |\n", k, med, n[k] } }' \
  "$DIR/results/results.csv" | sort | { echo "| test | metric | app version | median | runs |"; echo "|---|---|---|---|---|"; cat; }
