#!/usr/bin/env bash
set -euo pipefail
dist=$(mktemp -d)
trap 'rm -f "$dist"/{toss-connector-x64.msi,tossfront-hub-aarch64,tossfront-hub-aarch64.sha256,manifest.json}; rmdir "$dist"' EXIT
touch "$dist"/{toss-connector-x64.msi,tossfront-hub-aarch64,tossfront-hub-aarch64.sha256}
cargo run -q -p toss-proto --example release_manifest -- write "$dist"
cargo run -q -p toss-proto --example release_manifest -- check "$dist"
python3 - "$dist/manifest.json" <<'PY'
import json
import sys
from pathlib import Path
path = Path(sys.argv[1])
manifest = json.loads(path.read_text())
manifest["deck_schema"] += 1
path.write_text(json.dumps(manifest))
PY
if result=$(cargo run -q -p toss-proto --example release_manifest -- check "$dist" 2>&1); then
  echo "Mismatched deck schema was accepted" >&2
  exit 1
fi
grep -F 'does not match DeckLayout.version' <<<"$result"
