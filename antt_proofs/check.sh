#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

ANTT_DIR="${ANTT_DIR:-../../rattle/antt}"
ANTT_BIN="${ANTT_BIN:-antt}"

if [ ! -d "$ANTT_DIR/lib" ]; then
  echo "error: ANTT_DIR ($ANTT_DIR) does not contain lib/. Set ANTT_DIR=/path/to/anthropics/rattle/antt" >&2
  exit 1
fi

ANTT_ABS="$(cd "$ANTT_DIR" && pwd)"
sed "s|__ANTT_DIR__|$ANTT_ABS|g" antt-project.template.json > antt-project.json

"$ANTT_BIN" check --no-cache src
