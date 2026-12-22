#!/bin/sh
set -eu

for dir in */; do
    [ -d "$dir" ] || continue
    dir_name="${dir%/}"

    for toml in "${dir_name}/qs_build.toml" "${dir_name}/qs_bin.toml"; do
        if [ -f "$toml" ]; then
            echo "[REMOVE] $toml"
            rm -f "$toml"
        fi
    done
done

echo "Done."
