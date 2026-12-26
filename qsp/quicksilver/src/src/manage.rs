use std::{
    fs,
    path::{
        Path,
        PathBuf
    }
};
use owo_colors::OwoColorize;
use crate::{
    output::Output,
    config::MainConfig,
    pkg::Manifest,
    qsf::QsQsf,
    vercmp::vercmp
};
use anyhow::{
    bail,
    Context,
    Result
};

pub enum VersionSpec {
    All,
    Exact(Vec<String>),
    Range {
        start: Option<String>,
        end: Option<String>
    }
}

pub fn parse_delete_target(
    raw: &str
) -> Result<(String, VersionSpec)> {
    let Some((pkg_part, rest)) = raw.split_once('[') else {
        return Ok((raw.trim().to_string(), VersionSpec::All));
    };

    let pkg_name = pkg_part.trim();
    if pkg_name.is_empty() {
        bail!("empty package name in {}", raw);
    }

    let inner = rest
        .strip_suffix(']')
        .with_context(|| {
            format!("missing closing ']' in {}", raw)
        })?
        .trim();

    if inner.is_empty() {
        bail!("empty version selector in {}", raw);
    }

    let clean = |s: &str| {
        s.trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string()
    };

    if let Some((left, right)) = inner.split_once("...") {
        let start = Some(clean(left)).filter(|s| !s.is_empty());
        let end = Some(clean(right)).filter(|s| !s.is_empty());

        if start.is_none() && end.is_none() {
            bail!("invalid empty range '[...]' in {}", raw);
        }

        return Ok((
            pkg_name.to_string(),
            VersionSpec::Range { start, end }
        ));
    }

    let versions: Vec<String> = inner
        .split(',')
        .map(clean)
        .filter(|s| !s.is_empty())
        .collect();

    if versions.is_empty() {
        bail!("no versions specified in {}", raw);
    }

    Ok((pkg_name.to_string(), VersionSpec::Exact(versions)))
}

fn find_pkg_base(
    qs_root: &Path,
    pkg_name: &str
) -> Result<PathBuf> {
    let candidates = [
        qs_root.join("programs").join(pkg_name),
        qs_root.join("programs/libs").join(pkg_name),
        qs_root.join("programs/system").join(pkg_name)
    ];

    candidates
        .into_iter()
        .find(|p| p.exists() && p.is_dir())
        .with_context(|| {
            format!("package '{}' is not installed", pkg_name)
        })
}

fn resolve_current(
    base_dir: &Path,
    current: &Path
) -> Option<PathBuf> {
    let target = fs::read_link(current).ok()?;
    if target.is_absolute() {
        Some(target)
    } else {
        Some(base_dir.join(&target))
    }
}

pub fn switch_version(
    qs_root: &Path,
    pkg_name: &str,
    version: &str,
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    let base_dir = find_pkg_base(qs_root, pkg_name)?;
    let target_dir = base_dir.join(version);
    if !target_dir.exists() || !target_dir.is_dir() {
        anyhow::bail!(
            "version {} of {} is not installed",
            version,
            pkg_name
        );
    }

    crate::qsp::active_version(&target_dir, cfg, out)?;
    crate::musl::refresh(qs_root, cfg, out)?;
    let _ = crate::libdb::LibIndex::rebuild(qs_root, out);
    out.succ(&format!(
        "link > {} to {}",
        pkg_name,
        version
    ));
    Ok(())
}

pub fn clean_up(
    qs_root: &Path,
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    let subdirs = [
        qs_root.join("programs"),
        qs_root.join("programs/libs"),
        qs_root.join("programs/system")
    ];

    let mut removed_count = 0usize;

    for dir in &subdirs {
        if !dir.exists() || !dir.is_dir() {
            continue;
        }

        for pkg in fs::read_dir(dir)? {
            let pkg = pkg?;
            let pkg_dir = pkg.path();

            if !pkg_dir.is_dir() {
                continue;
            }

            let pkg_name = pkg
                .file_name()
                .to_string_lossy()
                .to_string();
            if dir.ends_with("programs")
                && (pkg_name == "libs" || pkg_name == "system")
            {
                continue;
            }

            let mut vers: Vec<PathBuf> = fs::read_dir(&pkg_dir)?
                .filter_map(|e| {
                    e.ok().map(|entry| entry.path())
                })
                .filter(|p| p.is_dir())
                .collect();

            if vers.len() <= 1 {
                continue;
            }

            vers.sort_by(|a, b| {
                let av = a
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let bv = b
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                vercmp(&av, &bv)
            });

            let current = pkg_dir.join("qs_current");
            let keep_dir = resolve_current(&pkg_dir, &current)
                .filter(|p| p.exists() && p.is_dir())
                .unwrap_or_else(|| vers.last().unwrap().clone());

            for ver_dir in vers {
                if ver_dir != keep_dir {
                    let ver_name = ver_dir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    fs::remove_dir_all(&ver_dir)
                        .with_context(|| {
                            format!(
                                "cleanup > failed to remove {}",
                                ver_dir.display()
                            )
                        })?;
                    out.succ(&format!(
                        "cleanup > removed {} {}",
                        pkg_name,
                        ver_name
                    ));
                    removed_count += 1;
                }
            }
            crate::qsp::active_version(&keep_dir, cfg, out)?;
        }
    }

    if removed_count == 0 {
        out.info(
            "cleanup > nothing to clean, all packages have only one version"
        );
    } else {
        crate::musl::refresh(qs_root, cfg, out)?;
        let _ = crate::libdb::LibIndex::rebuild(qs_root, out);
        out.succ(&format!(
            "cleanup > removed {} old version(s)",
            removed_count
        ));
    }

    Ok(())
}

pub fn delete_pkg(
    qs_root: &Path,
    raw_target: &str,
    cfg: &MainConfig,
    qsf: &QsQsf,
    force: bool,
    out: &Output
) -> Result<()> {
    let (pkg_name, spec) = parse_delete_target(raw_target)?;
    let base_dir = find_pkg_base(qs_root, &pkg_name)?;
    let current = base_dir.join("qs_current");
    let bin_dir = Path::new(&cfg.sysroot).join("usr/bin");

    let mut installed: Vec<String> = fs::read_dir(&base_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    installed.sort();

    let will_remove_all = match &spec {
        VersionSpec::All => true,
        VersionSpec::Exact(list) => {
            installed.iter().all(|v| list.contains(v))
        }
        VersionSpec::Range { start, end } => {
            installed.iter().all(|v| {
                let after = start
                    .as_ref()
                    .map(|s| {
                        vercmp(v, s) != std::cmp::Ordering::Less
                    })
                    .unwrap_or(true);
                let before = end
                    .as_ref()
                    .map(|e| {
                        vercmp(v, e) != std::cmp::Ordering::Greater
                    })
                    .unwrap_or(true);
                after && before
            })
        }
    };

    if will_remove_all {
        let rev_deps = find_reverse_deps(
            qs_root,
            &pkg_name,
            cfg,
            qsf
        );
        if !rev_deps.is_empty() {
            if force {
                out.warn(&format!(
                    "remove > forcing removal of '{}', required by: {}",
                    pkg_name,
                    rev_deps.join(", ")
                ));
            } else {
                bail!(
                    "remove > cannot remove '{}', required by installed package(s): {} (use -F / --force to override)",
                    pkg_name,
                    rev_deps.join(", ")
                );
            }
        }
    }

    if matches!(spec, VersionSpec::All) {
        if let Some(resolved) = resolve_current(&base_dir, &current) {
            crate::qsp::unlink_bins(
                &resolved.join("bin"),
                &bin_dir
            );
        }
        fs::remove_dir_all(&base_dir)
            .with_context(|| {
                format!(
                    "remove > failed to remove {}",
                    base_dir.display()
                )
            })?;
        crate::musl::refresh(qs_root, cfg, out)?;
        let _ = crate::libdb::LibIndex::rebuild(qs_root, out);
        out.succ(&format!("remove > {}", pkg_name));
        return Ok(());
    }

    let to_delete: Vec<String> = match spec {
        VersionSpec::All => unreachable!(),
        VersionSpec::Exact(list) => {
            for v in &list {
                if !installed.contains(v) {
                    bail!(
                        "remove > {} {} is not installed",
                        pkg_name,
                        v
                    );
                }
            }
            list
        }
        VersionSpec::Range { start, end } => {
            installed
                .iter()
                .filter(|v| {
                    let after = start
                        .as_ref()
                        .map(|s| {
                            vercmp(v, s) != std::cmp::Ordering::Less
                        })
                        .unwrap_or(true);
                    let before = end
                        .as_ref()
                        .map(|e| {
                            vercmp(v, e) != std::cmp::Ordering::Greater
                        })
                        .unwrap_or(true);
                    after && before
                })
                .cloned()
                .collect()
        }
    };

    if to_delete.is_empty() {
        bail!(
            "remove > no matching versions found for {}",
            raw_target
        );
    }

    let active_ver: Option<String> = resolve_current(&base_dir, &current)
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()));
    let mut active_was_deleted = false;

    for ver in &to_delete {
        let target_dir = base_dir.join(ver);
        if active_ver.as_deref() == Some(ver.as_str()) {
            crate::qsp::unlink_bins(
                &target_dir.join("bin"),
                &bin_dir
            );
            let _ = fs::remove_file(&current);
            active_was_deleted = true;
        }
        fs::remove_dir_all(&target_dir)
            .with_context(|| {
                format!(
                    "remove > failed to remove {}",
                    target_dir.display()
                )
            })?;
        out.succ(&format!(
            "remove > removed {} {}",
            pkg_name,
            ver
        ));
    }

    let mut remaining: Vec<PathBuf> = fs::read_dir(&base_dir)?
        .filter_map(|e| {
            e.ok().map(|entry| entry.path())
        })
        .filter(|p| p.is_dir())
        .collect();

    if remaining.is_empty() {
        let _ = fs::remove_dir(&base_dir);
        out.debug(&format!(
            "no versions left, removed {}",
            base_dir.display()
        ));
    } else if active_was_deleted {
        remaining.sort_by(|a, b| {
            let av = a
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let bv = b
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            vercmp(&av, &bv)
        });
        if let Some(fallback) = remaining.last() {
            crate::qsp::active_version(fallback, cfg, out)?;
            if let Some(fallback_ver) = fallback.file_name() {
                out.info(&format!(
                    "remove > link > switch active version of {} to {}",
                    pkg_name,
                    fallback_ver.to_string_lossy()
                ));
            }
        }
    }
    crate::musl::refresh(qs_root, cfg, out)?;
    let _ = crate::libdb::LibIndex::rebuild(qs_root, out);
    Ok(())
}

fn extract_dep_name(raw: &str) -> &str {
    let without_flags = raw
        .split('[')
        .next()
        .unwrap_or(raw);

    let ops = [">=", "<=", ">", "<", "="];
    for op in ops {
        if let Some((name, _)) = without_flags.split_once(op) {
            return name.trim();
        }
    }
    without_flags.trim()
}

fn find_reverse_deps(
    qs_root: &Path,
    target_pkg: &str,
    cfg: &crate::config::MainConfig,
    qsf: &crate::qsf::QsQsf
) -> Vec<String> {
    let categories = [
        qs_root.join("programs"),
        qs_root.join("programs/libs"),
        qs_root.join("programs/system")
    ];

    let mut dependents = Vec::new();

    for cat_dir in &categories {
        let Ok(entries) = fs::read_dir(cat_dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let pkg_dir = entry.path();
            if !pkg_dir.is_dir() {
                continue;
            }

            let pkg_name = entry
                .file_name()
                .to_string_lossy()
                .to_string();

            if cat_dir.ends_with("programs")
                && (pkg_name == "libs" || pkg_name == "system")
            {
                continue;
            }
            if pkg_name == target_pkg {
                continue;
            }

            let Ok(vers) = fs::read_dir(&pkg_dir) else {
                continue;
            };
            for ver_entry in vers.flatten() {
                let ver_dir = ver_entry.path();
                let Ok(meta) = fs::symlink_metadata(&ver_dir) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if !meta.file_type().is_dir() {
                    continue;
                }

                let manifest_path = [
                    "qs_build.toml",
                    "qs_bin.toml",
                    "qs_meta.toml",
                    "manifest.toml"
                ]
                .iter()
                .map(|n| ver_dir.join(n))
                .find(|p| p.exists());
                let Some(mpath) = manifest_path else {
                    continue;
                };
                let Ok(manifest) = Manifest::load_manifest(&mpath) else {
                    continue;
                };

                let active_flags = manifest.resolve_flags(cfg, qsf);
                let mut deps = manifest.resolve_deps(&active_flags);
                deps.extend(manifest.build_deps.iter().cloned());

                if deps
                    .iter()
                    .any(|d| extract_dep_name(d) == target_pkg)
                {
                    let ver_name = ver_entry
                        .file_name()
                        .to_string_lossy()
                        .to_string();
                    let label = format!("{}@{}", pkg_name, ver_name);
                    if !dependents.contains(&label) {
                        dependents.push(label);
                    }
                    break;
                }
            }
        }
    }

    dependents.sort();
    dependents
}

pub fn handle_package_cmd(
    args: &[String],
    qs_root: &Path,
    qsf: &mut QsQsf,
    out: &Output
) -> Result<()> {
    let sub = args[0].trim();

    if sub == "@v" || sub == "@version" {
        let pkg_name = args.get(1).context(
            "package > missing package name for -p@v <PKG>"
        )?;
        return pkg_versions(qs_root, pkg_name, out);
    }

    if sub.starts_with("@m") || sub.starts_with("@manifest") {
        let ver_filter = extract_bracket_arg(sub)?;
        let key = args.get(1).context(
            "package > missing manifest key for -p@m <KEY> <PKG>"
        )?;
        let pkg_name = args.get(2).context(
            "package > missing package name for -p@m <KEY> <PKG>"
        )?;
        return pkg_manifest_field(
            qs_root,
            pkg_name,
            ver_filter.as_deref(),
            key,
            out
        );
    }

    if sub.starts_with("@f") || sub.starts_with("@flags") {
        let raw_flags = extract_bracket_arg(sub)
            .context(
                "package > invalid flag syntax, expected -p@f[\"a\", \"-b\"] <PKG>"
            )?
            .context(
                "package > missing flags in brackets, expected -p@f[\"a\", \"-b\"] <PKG>"
            )?;
        let pkg_name = args.get(1).context(
            "package > missing package name for -p@f"
        )?;
        return pkg_edit_flags(
            qs_root,
            pkg_name,
            &raw_flags,
            qsf,
            out
        );
    }

    bail!(
        "package > unknown subcommand '{}', expected @v, @m, or @f",
        sub
    );
}

fn extract_bracket_arg(
    sub: &str
) -> Result<Option<String>> {
    let Some((_, rest)) = sub.split_once('[') else {
        return Ok(None);
    };
    let inner = rest
        .strip_suffix(']')
        .with_context(|| {
            format!("missing closing ']' in '{}'", sub)
        })?
        .trim();
    Ok(Some(inner.to_string()))
}

fn pkg_versions(
    qs_root: &Path,
    pkg_name: &str,
    out: &Output
) -> Result<()> {
    let mut installed_vers = Vec::new();
    let mut active_ver: Option<String> = None;

    if let Ok(base_dir) = find_pkg_base(qs_root, pkg_name) {
        if let Ok(link) = fs::read_link(base_dir.join("qs_current")) {
            active_ver = link
                .file_name()
                .map(|s| s.to_string_lossy().to_string());
        }
        if let Ok(entries) = fs::read_dir(&base_dir) {
            for e in entries.flatten() {
                if e.path().is_dir() && e.file_name() != "qs_current" {
                    installed_vers.push(
                        e.file_name().to_string_lossy().to_string()
                    );
                }
            }
        }
        installed_vers.sort_by(|a, b| vercmp(a, b));
    }

    let mut repo_vers = Vec::new();
    let db_path = qs_root.join("db/amalgam.db.zst");
    if db_path.exists() {
        if let Ok(index) = crate::repo::RepoIndex::load_from_zst(&db_path) {
            for p in index
                .packages
                .iter()
                .filter(|p| p.name == pkg_name)
            {
                let tag = format!("{} ({})", p.version, p.kind);
                if !repo_vers.contains(&tag) {
                    repo_vers.push(tag);
                }
            }
            repo_vers.sort_by(|a, b| {
                let av = a.split_whitespace().next().unwrap_or(a);
                let bv = b.split_whitespace().next().unwrap_or(b);
                vercmp(av, bv)
            });
        }
    }

    if installed_vers.is_empty() && repo_vers.is_empty() {
        bail!(
            "package > '{}' is neither installed nor found in database",
            pkg_name
        );
    }

    out.info(&format!("package > {}:", pkg_name));

    if !installed_vers.is_empty() {
        let formatted: Vec<String> = installed_vers
            .iter()
            .map(|v| {
                if active_ver.as_deref() == Some(v.as_str()) {
                    format!("{}*", v).green().bold().to_string()
                } else {
                    v.clone()
                }
            })
            .collect();
        println!("  installed: {}", formatted.join(", "));
    }

    if !repo_vers.is_empty() {
        println!("  available: {}", repo_vers.join(", "));
    }

    Ok(())
}

fn resolve_toml_path<'a>(
    val: &'a toml::Value,
    path: &str
) -> Option<&'a toml::Value> {
    if let Some(v) = val.get(path) {
        return Some(v);
    }
    let mut current = val;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

fn pkg_manifest_field(
    qs_root: &Path,
    pkg_name: &str,
    ver_filter: Option<&str>,
    key: &str,
    out: &Output
) -> Result<()> {
    let base_dir = find_pkg_base(qs_root, pkg_name)?;
    let ver_dir = match ver_filter {
        Some(raw_v) => {
            let clean_v = raw_v
                .trim()
                .trim_matches('"')
                .trim_matches('\'');

            let d = base_dir.join(clean_v);
            if !d.is_dir() {
                bail!(
                    "package > version '{}' of '{}' is not installed",
                    clean_v,
                    pkg_name
                );
            }
            d
        }
        None => {
            let current = base_dir.join("qs_current");
            resolve_current(&base_dir, &current)
                .with_context(|| {
                    format!(
                        "package > no active version for '{}'",
                        pkg_name
                    )
                })?
        }
    };

    let manifest_path = [
        "qs_build.toml",
        "qs_bin.toml",
        "qs_meta.toml",
        "manifest.toml"
    ]
    .iter()
    .map(|name| ver_dir.join(name))
    .find(|p| p.exists())
    .with_context(|| {
        format!(
            "package > manifest not found in {}",
            ver_dir.display()
        )
    })?;

    let content = fs::read_to_string(&manifest_path)?;
    let table: toml::Value = toml::from_str(&content)?;

    let found = resolve_toml_path(&table, key)
        .or_else(|| {
            table
                .get("source")
                .and_then(|s| resolve_toml_path(s, key))
        });

    match found {
        Some(val) => {
            out.info(&format!("{} [{}]:", pkg_name, key));
            println!("  {}", val);
            Ok(())
        }
        None => bail!(
            "package > key '{}' not found in manifest of '{}'",
            key,
            pkg_name
        )
    }
}

fn pkg_edit_flags(
    qs_root: &Path,
    pkg_name: &str,
    raw_flags: &str,
    qsf: &mut QsQsf,
    out: &Output
) -> Result<()> {
    let parsed: Vec<String> = raw_flags
        .split(',')
        .map(|s| {
            s.trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();

    if parsed.is_empty() {
        bail!(
            "package > empty flag list provided for '{}'",
            pkg_name
        );
    }

    if let Ok(base_dir) = find_pkg_base(qs_root, pkg_name) {
        let current = base_dir.join("qs_current");
        if let Some(active) = resolve_current(&base_dir, &current) {
            let manifest_path = [
                "qs_build.toml",
                "qs_bin.toml",
                "qs_meta.toml",
                "manifest.toml"
            ]
            .iter()
            .map(|n| active.join(n))
            .find(|p| p.exists());

            if let Some(mpath) = manifest_path {
                if let Ok(m) = Manifest::load_manifest(&mpath) {
                    for raw in &parsed {
                        let flag_name = raw
                            .strip_prefix('+')
                            .or_else(|| raw.strip_prefix('-'))
                            .unwrap_or(raw);
                        if !m.use_flags.contains_key(flag_name) {
                            let mut avail: Vec<&String> = m
                                .use_flags
                                .keys()
                                .collect();
                            avail.sort();
                            bail!(
                                "package > flag '{}' not supported by '{}'\n  available: {}",
                                flag_name,
                                pkg_name,
                                avail
                                    .iter()
                                    .map(|s| s.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            );
                        }
                    }
                }
            }
        }
    }

    qsf.packages.insert(pkg_name.to_string(), parsed.clone());
    qsf.save(qs_root)?;

    out.succ(&format!(
        "qsf > updated '{}' flags -> [{}]",
        pkg_name,
        parsed.join(", ")
    ));
    Ok(())
}
