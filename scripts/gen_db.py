import os, tarfile, tomllib, subprocess
from pathlib import Path

packages = []

for qsp_path in sorted(Path("qsp").rglob("*.qsp")):
    with tarfile.open(qsp_path, "r:gz") as tar:
        manifest_member = next(
            (m for m in tar.getmembers() if os.path.basename(m.name) in ("qs_build.toml", "qs_bin.toml", "manifest.toml")),
            None
        )
        if not manifest_member:
            continue
        data = tomllib.loads(tar.extractfile(manifest_member).read().decode("utf-8"))

    rel_path = qsp_path.as_posix()
    src_type = data.get("source", {}).get("type", "Source")

    if src_type == "Binary":
        kind = "qbin"
        parts = rel_path.split("/")
        arch = f'"{parts[2]}"' if len(parts) >= 3 and parts[1] == "bin" else '"x86_64"'
    elif src_type == "Meta":
        kind = "qmet"
        arch = None
    else:
        kind = "qsrc"
        arch = None

    packages.append((data, kind, arch, rel_path))

lines = []
for data, kind, arch, rel_path in packages:
    lines.append("[[packages]]")
    lines.append(f'name = "{data["name"]}"')
    lines.append(f'version = "{data["version"]}"')
    lines.append(f'level = {data.get("level", 0)}')
    lines.append(f'kind = "{kind}"')
    if arch:
        lines.append(f'arch = {arch}')
    lines.append(f'qsp_rel_path = "{rel_path}"')
    lines.append(f'deps = {data.get("deps", [])}')
    lines.append(f'build_deps = {data.get("build_deps", [])}')
    lines.append("")
    use_tbl = data.get("use", {})
    for flag_name, rule in use_tbl.items():
        lines.append(f"[packages.use.{flag_name}]")
        lines.append(f"default = {'true' if rule.get('default', False) else 'false'}")
        lines.append(f"deps = {rule.get('deps', [])}")
        lines.append(f"enable_args = {rule.get('enable_args', [])}")
        lines.append(f"disable_args = {rule.get('disable_args', [])}")


Path("amalgam.db.toml").write_text("\n".join(lines), encoding="utf-8")
subprocess.run(["zstd", "-f", "-3", "amalgam.db.toml", "-o", "amalgam.db.zst"], check=True)
Path("amalgam.db.toml").unlink()
print(f"Generated amalgam.db.zst with {len(packages)} packages")
