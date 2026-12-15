#!/usr/bin/env bash
# List checked entry points and test targets for task 018.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
nieve=${1:-target/debug/nieve}

while IFS= read -r -d '' file; do
    if rg -q '^[[:space:]]*(pub )?function main\(' "$file"; then
        "$nieve" check "$file" --host src/cli/run/sys --host src/cli/run/cli >/dev/null
        printf 'run %s\n' "$file"
    fi
done < <(find examples/run -name '*.nv' -type f -print0 | sort -z)

# Use runner discovery so inline tests and package test modules resolve in context.
for target in examples/test examples/test/package crates/nieve_core_lib/nv; do
    if rg -q '^\s*#\[test(\]|\(|::)' "$target" -g '*.nv'; then
        printf 'test %s\n' "$target"
        "$nieve" test "$target" --list --format json
    fi
done

# Embedding samples declare named entries and require an external host package.
while read -r script host entries; do
    "$nieve" check "examples/host/scripts/$script" --host "examples/host/$host" >/dev/null
    printf 'embed examples/host/scripts/%s (%s)\n' "$script" "$entries"
done <<'HOST_CASES'
count_lines.nv net count_lines
joined.nv engine player_joined
load_config.nv files load
routes.nv net start
HOST_CASES
