#!/usr/bin/env bash
# Regenerate golden decompile traces with the local oracle build.
#
#   ORACLE=/path/to/cipsoft-tibia-77-server-re/build/game \
#   RUNTIME=/path/to/cipsoft-772/runtime \
#   crates/tfs-rust-parity/tools/regen-golden.sh [name...]
#
# RUNTIME is the directory holding the oracle's `.tibia` config. The original server
# reads `$HOME/.tibia`, so the oracle runs with HOME=RUNTIME. Without names, every scenario is regenerated.
set -euo pipefail
: "${ORACLE:?set ORACLE to the decompile game binary built with parity_oracle.cc}"
: "${RUNTIME:?set RUNTIME to the directory holding .tibia}"
crate="$(cd "$(dirname "$0")/.." && pwd)"
if [ "$#" -eq 0 ]; then
  set -- $(cd "$crate/scenarios" && ls *.scenario | sed 's/\.scenario$//')
fi
for name in "$@"; do
  (cd "$RUNTIME" && HOME="$RUNTIME" "$ORACLE" parity "$crate/scenarios/$name.scenario" "$crate/golden/$name.jsonl" >/dev/null)
  echo "$name: $(wc -l < "$crate/golden/$name.jsonl") lines"
done
