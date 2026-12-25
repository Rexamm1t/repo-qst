import json, os, tarfile, tomllib, subprocess
from pathlib import Path

packages = []

MANIFEST_NAMES = (
    "qs_build.toml",
    "qs_bin.toml",
    "qs_meta.toml",
    "manifest.toml"
)

for qsp_path in sorted(Path("qsp").rglob("*.qsp")):
    with tarfile.open(qsp_path, "r:gz") as tar:
        manifest_member = next(
            (
                m for m in tar.getmembers()
                if os.path.basename(m.name) in MANIFEST_NAMES
            ),
            None
        )
        if not manifest_member:
            print(f"warn: no manifest in {qsp_path}")
            continue
        data = tomllib.loads(
            tar.extractfile(manifest_member).read().decode("utf-8")
        )

    rel_path = qsp_path.as_posix()
    src_type = data.get("source", {}).get("type", "source").lower()

    if src_type == "binary":
        kind = "qbin"
        parts = rel_path.split("/")
        arch = parts[2] if len(parts) >= 3 and parts[1] == "bin" else "x86_64"
    elif src_type == "meta":
        kind = "qmet"
        arch = None
    else:
        kind = "qsrc"
        arch = None

    packages.append((data, kind, arch, rel_path))

lines = []
for data, kind, arch, rel_path in packages:
    lines.append("[[packages]]")
    lines.append(f"name = {json.dumps(data['name'])}")
    lines.append(f"version = {json.dumps(data['version'])}")
    lines.append(f"level = {data.get('level', 0)}")
    lines.append(f"kind = {json.dumps(kind)}")
    if arch:
        lines.append(f"arch = {json.dumps(arch)}")
    lines.append(f"qsp_rel_path = {json.dumps(rel_path)}")
    lines.append(f"deps = {json.dumps(data.get('deps', []))}")
    lines.append(f"build_deps = {json.dumps(data.get('build_deps', []))}")
    lines.append("")

    for flag_name, rule in data.get("use", {}).items():
        lines.append(f"[packages.use.{json.dumps(flag_name)}]")
        lines.append(
            f"default = {'true' if rule.get('default', False) else 'false'}"
        )
        lines.append(f"deps = {json.dumps(rule.get('deps', []))}")
        lines.append(
            f"enable_args = {json.dumps(rule.get('enable_args', []))}"
        )
        lines.append(
            f"disable_args = {json.dumps(rule.get('disable_args', []))}"
        )
        lines.append("")

Path("amalgam.db.toml").write_text(
    "\n".join(lines), encoding="utf-8"
)
subprocess.run(
    ["zstd", "-f", "-3", "amalgam.db.toml", "-o", "amalgam.db.zst"],
    check=True
)
Path("amalgam.db.toml").unlink()
print(f"Generated amalgam.db.zst with {len(packages)} packages")
