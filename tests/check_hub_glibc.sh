#!/usr/bin/env bash
set -euo pipefail
if (($# == 0)); then exit 2; fi
for binary in "$@"; do
  max=$(readelf --version-info "$binary" | awk 'match($0,/GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?/) { print substr($0,RSTART+6,RLENGTH-6) }' | sort -V | tail -n 1)
  echo "$binary: maximum required glibc ${max:-unknown} (limit 2.36)"
  test -n "$max"
  test "$(printf '%s\n' "$max" 2.36 | sort -V | tail -n1)" = 2.36
done
