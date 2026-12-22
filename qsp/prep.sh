#!/bin/sh
set -eu

TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT

get_toml_val() {
    file="$1"
    key="$2"
    grep -E "^[[:space:]]*${key}[[:space:]]*=" "$file" | head -n 1 | sed -E 's/^[^=]+=[[:space:]]*["'\'']?([^"'\''#]+)["'\'']?.*/\1/' | xargs
}

for dir in */; do
    [ -d "$dir" ] || continue
    dir_name="${dir%/}"

    if [ -f "${dir_name}/qs_build.toml" ]; then
        toml="${dir_name}/qs_build.toml"
        pkg_name=$(get_toml_val "$toml" "name")
        [ -z "$pkg_name" ] && pkg_name="$dir_name"
        pkg_ver=$(get_toml_val "$toml" "version")

        if [ -z "$pkg_ver" ]; then
            echo "[SKIP] ${toml}: version not found"
        else
            out_qsp="${pkg_name}-${pkg_ver}.src.qsp"
            echo "[PACK] ${dir_name} -> ${out_qsp}"
            tar -czf "${TMP_DIR}/${out_qsp}" \
                --exclude="*.qsp" \
                --exclude="qs_bin.toml" \
                -C "${dir_name}" .
            mv "${TMP_DIR}/${out_qsp}" "${dir_name}/${out_qsp}"
        fi
    fi

    if [ -f "${dir_name}/qs_bin.toml" ]; then
        toml="${dir_name}/qs_bin.toml"
        pkg_name=$(get_toml_val "$toml" "name")
        [ -z "$pkg_name" ] && pkg_name="$dir_name"
        pkg_ver=$(get_toml_val "$toml" "version")

        if [ -z "$pkg_ver" ]; then
            echo "[SKIP] ${toml}: version not found"
        else
            out_qsp="${pkg_name}-${pkg_ver}.bin.qsp"
            echo "[PACK] ${dir_name} -> ${out_qsp}"
            tar -czf "${TMP_DIR}/${out_qsp}" \
                --exclude="*.qsp" \
                --exclude="qs_build.toml" \
                -C "${dir_name}" .
            mv "${TMP_DIR}/${out_qsp}" "${dir_name}/${out_qsp}"
        fi
    fi
done

echo "Done."

