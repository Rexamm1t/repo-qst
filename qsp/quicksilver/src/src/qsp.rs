use std::{
    collections::{
        HashMap,
        HashSet
    },
    fs,
    io::{
        self,
        Write
    },
    os::unix::fs::symlink,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::{
    bail,
    Result,
    Context
};
use crate::{
    config::MainConfig,
    fetch::fetch_distfile,
    output::{
        Output,
        StrEntry,
        detect_action,
        print_str_entry
    },
    pkg::{
        Manifest,
        Type
    },
    qsf::QsQsf,
    repo::{
        RepoIndex,
        fetch_qsp
    },
    vercmp::vercmp
};

pub struct InstallLoop {
    pub qsp_path: PathBuf,
    pub unpack_dir: PathBuf,
    pub target_dir: PathBuf,
    pub entry: StrEntry,
    pub use_args: Vec<String>,
    pub wave: usize
}

pub enum InstallTarget {
    LocalFile(PathBuf),
    Repo {
        name: String,
        prefer_bin: bool,
        ignore_flags: bool,
        ver_req: Option<VersionReq>
    }
}

#[derive(Clone)]
struct DevSpec {
    name: String,
    ver_req: Option<VersionReq>,
    required_flags: HashMap<String, bool>
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VersionOp {
    Eq,
    Ge,
    Le,
    Gt,
    Lt
}

#[derive(Clone)]
pub struct VersionReq {
    op: VersionOp,
    version: String
}

pub fn match_version(
    actual: &str,
    req: &VersionReq
) -> bool {
    let ord = vercmp(actual, &req.version);
    match req.op {
        VersionOp::Eq => ord.is_eq(),
        VersionOp::Ge => ord.is_ge(),
        VersionOp::Le => ord.is_le(),
        VersionOp::Gt => ord.is_gt(),
        VersionOp::Lt => ord.is_lt()
    }
}

fn parse_dep_spec(
    raw: &str
) -> Result<DevSpec> {
    let trimmed = raw.trim();

    let (head_part, required_flags) = if let Some((head, rest)) = trimmed
        .split_once('[')
    {
        let inner = rest
            .strip_suffix(']')
            .with_context(|| {
                format!(
                    "qs_think > missing closing ']' in dependency '{}'",
                    raw
                )
            })?
            .trim();

        let mut flags = HashMap::new();
        for token in inner
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            if let Some(flag) = token.strip_prefix('-') {
                if flag.is_empty() {
                    bail!("qs_think > invalid flag token '-' in '{}'", raw);
                }
                flags.insert(flag.to_string(), false);
            } else {
                let flag = token
                    .strip_prefix('+')
                    .unwrap_or(token)
                    .trim();
                if flag.is_empty() {
                    bail!("qs_think > invalid flag token '+' in '{}'", raw);
                }
                flags.insert(flag.to_string(), true);
            }
        }
        (head.trim(), flags)
    } else {
        (trimmed, HashMap::new())
    };

    let ops = [
        (">=", VersionOp::Ge),
        ("<=", VersionOp::Le),
        (">", VersionOp::Gt),
        ("<", VersionOp::Lt),
        ("=", VersionOp::Eq)
    ];

    for (sym, op) in ops {
        if let Some((pkg_part, ver_part)) = head_part.split_once(sym) {
            let name = pkg_part.trim();
            let ver = ver_part.trim().trim_matches('"');
            if name.is_empty() || ver.is_empty() {
                bail!(
                    "qs_think > invalid version constraint in '{}'",
                    raw
                );
            }
            return Ok(DevSpec {
                name: name.to_string(),
                ver_req: Some(VersionReq {
                    op,
                    version: ver.to_string()
                }),
                required_flags
            });
        }
    }

    if head_part.is_empty() {
        bail!("qs_think > empty package name in dependency '{}'", raw);
    }

    Ok(DevSpec {
        name: head_part.to_string(),
        ver_req: None,
        required_flags
    })
}

pub fn unpack_qsp(
    qsp_path: &Path,
    cfg: &MainConfig,
    out: &Output
) -> Result<(PathBuf, Manifest)> {
    let work_dir = if cfg.in_ram {
        PathBuf::from("/tmp/quicksilver/work_dir")
    } else {
        Path::new(&cfg.qs_root_dir).join("work_dir")
    };

    fs::create_dir_all(&work_dir)?;
    out.debug(&format!("unpack_qsp > created {}", work_dir.display()));

    let tmp_dir = work_dir.join("unpacked_tmp");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir)?;

    let open_qsp = fs::File::open(qsp_path)
        .with_context(|| {
            format!("unpack_qsp > failed to open {}", qsp_path.display())
        })?;
    let dec = flate2::read::GzDecoder::new(open_qsp);
    let mut qsp_arch = tar::Archive::new(dec);
    qsp_arch.unpack(&tmp_dir)
        .with_context(|| {
            format!(
                "unpack_qsp > failed to unpack {}",
                qsp_path.display()
            )
        })?;

    let manifest_path = [
        "qs_build.toml",
        "qs_bin.toml",
        "qs_meta.toml",
        "manifest.toml"
    ]
        .iter()
        .map(|name| tmp_dir.join(name))
        .find(|path| path.exists())
        .with_context(|| {
            format!(
                "unpack_qsp > manifest not found in {}",
                qsp_path.display()
            )
        })?;

    let manifest = Manifest::load_manifest(&manifest_path)
        .with_context(|| {
            format!(
                "unpack_qsp > failed to load qsp manifest in {}",
                qsp_path.display()
            )
        })?;

    let unpack_dir = work_dir.join(format!(
        "{}-{}",
        manifest.name,
        manifest.version
    ));
    let _ = fs::remove_dir_all(&unpack_dir);
    fs::rename(&tmp_dir, &unpack_dir)
        .with_context(|| {
            format!(
                "unpack_qsp > failed to move to {}",
                unpack_dir.display()
            )
        })?;

    out.succ(&format!(
        "unpack_qsp > {} {} ready",
        manifest.name,
        manifest.version
    ));

    Ok((unpack_dir, manifest))
}

fn run_commands(
    commands: &[String],
    work_dir: &Path,
    unpack_dir: &Path,
    target_dir: &Path,
    cfg: &MainConfig,
    use_args: &[String]
) -> Result<()> {
    let sandbox_home = unpack_dir.join(".qs_home");
    fs::create_dir_all(&sandbox_home)?;
    for sub in [".cache", ".config", ".local/share", ".local/state"] {
        fs::create_dir_all(sandbox_home.join(sub))?;
    }

    let env = crate::isolated::collect_isolated_env(
        Path::new(&cfg.qs_root_dir),
        cfg,
        &sandbox_home
    );

    let host_triplet = std::process::Command::new("cc")
        .arg("-dumpmachine")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{}-unknown-linux-gnu", std::env::consts::ARCH));

    let target_arch = if cfg.build.target_arch.is_empty() {
        crate::musl::musl_arch()
    } else {
        cfg.build.target_arch.clone()
    };

    let target_triplet = format!("{}-linux-musl", target_arch);

    let resolved_use_args: Vec<String> = use_args
        .iter()
        .map(|arg| {
            arg.replace("$BUILD_TRIPLET", &host_triplet)
                .replace("$TARGET_TRIPLET", &target_triplet)
                .replace("$ARCH", &target_arch)
                .replace("$SYSROOT", &cfg.sysroot)
                .replace("$QS_ROOT", &cfg.qs_root_dir)
                .replace("$PKG_DIR", &target_dir.to_string_lossy())
        })
        .collect();

    for cmd in commands {
        let mut command = std::process::Command::new("sh");
        command
            .arg("-c")
            .arg(cmd)
            .current_dir(work_dir)
            .env("MAKE_JOBS", cfg.make_jobs.to_string())
            .env("PKG_DIR", target_dir)
            .env("SYSROOT", &cfg.sysroot)
            .env("QS_ROOT", &cfg.qs_root_dir)
            .env("BUILD_TRIPLET", &host_triplet)
            .env("TARGET_TRIPLET", &target_triplet)
            .env("ARCH", &target_arch)
            .env("USE_ARGS", resolved_use_args.join(" "));

        env.apply(&mut command);

        let status = command
            .status()
            .with_context(|| {
                format!("failed to spawn command: {}", cmd)
            })?;

        if !status.success() {
            anyhow::bail!("command exited with err: {}", cmd);
        }
    }
    Ok(())
}

pub fn qs_think(
    targets: &[String],
    cfg: &MainConfig,
    qsf: &QsQsf,
    yes: bool,
    out: &Output
) -> Result<Option<Vec<InstallLoop>>> {
    let qs_root = Path::new(&cfg.qs_root_dir);
    let mut ctx = ResolveCtx {
        qs_root,
        cfg,
        qsf,
        out,
        cached_index: None,
        visited: HashSet::new(),
        visiting_build: HashSet::new(),
        visited_all: HashSet::new(),
        forced_flags: HashMap::new(),
        plan: Vec::with_capacity(targets.len())
    };

    let empry_reqs = HashMap::new();
    for raw_target in targets {
        let target = parse_install_target(raw_target);
        ctx.resolve_target(target, &empry_reqs, "cli", false, false)?;
    }

    println!();
    for item in &ctx.plan {
        print_str_entry(&item.entry);
    }
    println!();

    if yes {
        return Ok(Some(ctx.plan));
    }

    print!(" yes > are you ready? y/n > ");
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let answer = input.trim().to_ascii_lowercase();

    if answer == "y" || answer == "yes" {
        Ok(Some(ctx.plan))
    } else {
        Ok(None)
    }
}

pub fn qs_fetch(
    plan: &[InstallLoop],
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    for item in plan {
        let m = &item.entry.manifest;
        match &m.source {
            Type::Source { url, sha256, .. } => {
                let src_dir = item.unpack_dir.join("src");
                if src_dir.exists() {
                    out.debug(&format!(
                        "qs_fetch > {} uses bundled src/",
                        m.name
                    ));
                    continue;
                }

                let Some(remote_url) = url.as_deref() else {
                    bail!(
                        "qs_fetch > missing 'src' dir and 'url' in {}",
                        item.qsp_path.display()
                    );
                };

                let fallback_name = format!("{}-{}.tar.gz", m.name, m.version);
                let archive_path = fetch_distfile(
                    remote_url,
                    sha256.as_deref(),
                    &fallback_name,
                    cfg,
                    out
                )?;

                extract_src_archive(&archive_path, &item.unpack_dir, out)?;
                out.succ(&format!(
                    "qs_fetch > {} sources verified",
                    m.name
                ));
            }
            Type::Binary { url, sha256, .. } => {
                let bin_dir = item.unpack_dir.join("bin");
                if bin_dir.exists() {
                    out.debug(&format!(
                        "qs_fetch > {} uses bundled bin/",
                        m.name
                    ));
                    continue;
                }

                if let Some(remote_url) = url.as_deref() {
                    let fallback_name = format!(
                        "{}-{}.bin.tar.gz",
                        m.name,
                        m.version
                    );
                    let archive_path = fetch_distfile(
                        remote_url,
                        sha256.as_deref(),
                        &fallback_name,
                        cfg,
                        out
                    )?;

                    let status = std::process::Command::new("tar")
                        .arg("-xf")
                        .arg(&archive_path)
                        .arg("-C")
                        .arg(&item.unpack_dir)
                        .status()?;

                    if !status.success() {
                        bail!(
                            "qs_fetch > failed to unpack binary archive for {}",
                            m.name
                        );
                    }
                    out.succ(&format!(
                        "qs_fetch > {} binary ready",
                        m.name
                    ));
                }
            }
            Type::Meta { .. } => {}
        }
    }
    Ok(())
}

pub fn qs_alone(
    plan: &[&InstallLoop],
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    for item in plan {
        let m = &item.entry.manifest;
        match &m.source {
            Type::Source { prepare, build, .. } => {
                let src_dir = item.unpack_dir.join("src");

                apply_patches(&item.unpack_dir, &src_dir, out)?;

                out.info(&format!("qs_alone > preparing {}...", m.name));
                run_commands(
                    prepare,
                    &src_dir,
                    &item.unpack_dir,
                    &item.target_dir,
                    cfg,
                    &item.use_args
                )?;

                out.info(&format!("qs_alone > building {}...", m.name));
                run_commands(
                    build,
                    &src_dir,
                    &item.unpack_dir,
                    &item.target_dir,
                    cfg,
                    &item.use_args
                )?;
                out.succ(&format!("qs_alone > {} built", m.name));
            }
            Type::Meta { prepare, build, .. } => {
                if !prepare.is_empty() {
                    out.info(&format!("qs_alone > preparing {}...", m.name));
                    run_commands(
                        prepare,
                        &item.unpack_dir,
                        &item.unpack_dir,
                        &item.target_dir,
                        cfg,
                        &item.use_args
                    )?;
                }
                if !build.is_empty() {
                    out.info(&format!("qs_alone > building {}...", m.name));
                    run_commands(
                        build,
                        &item.unpack_dir,
                        &item.unpack_dir,
                        &item.target_dir,
                        cfg,
                        &item.use_args
                    )?;
                }
                if !prepare.is_empty() || !build.is_empty() {
                    out.succ(&format!("qs_alone > {} built", m.name));
                }
            }
            Type::Binary { .. } => {}
        }
    }
    Ok(())
}

pub fn qs_out(
    plan: &[&InstallLoop],
    cfg: &MainConfig,
    libdb: &crate::libdb::LibIndex,
    out: &Output
) -> Result<()> {
    for item in plan {
        let m = &item.entry.manifest;
        fs::create_dir_all(&item.target_dir)?;

        match &m.source {
            Type::Source { install, .. } => {
                let src_dir = item.unpack_dir.join("src");
                out.info(&format!("qs_out > installing {}...", m.name));
                run_commands(
                    install,
                    &src_dir,
                    &item.unpack_dir,
                    &item.target_dir,
                    cfg,
                    &item.use_args
                )?;
            }
            Type::Binary { install, .. } => {
                if !install.is_empty() {
                    out.info(&format!("qs_out > installing {}...", m.name));
                    run_commands(
                        install,
                        &item.unpack_dir,
                        &item.unpack_dir,
                        &item.target_dir,
                        cfg,
                        &item.use_args
                    )?;
                } else {
                    let src_bin = item.unpack_dir.join("bin");
                    if src_bin.exists() && src_bin.is_dir() {
                        let dst_bin = item.target_dir.join("bin");
                        fs::create_dir_all(&dst_bin)?;
                        for entry in fs::read_dir(&src_bin)? {
                            let entry = entry?;
                            if entry.path().is_file() {
                                fs::copy(
                                    entry.path(),
                                    dst_bin.join(entry.file_name())
                                )?;
                            }
                        }
                    }
                }
            }
            Type::Meta { install, .. } => {
                if !install.is_empty() {
                    out.info(&format!(
                        "qs_out > installing meta {}...",
                        m.name
                    ));
                    run_commands(
                        install,
                        &item.unpack_dir,
                        &item.unpack_dir,
                        &item.target_dir,
                        cfg,
                        &item.use_args
                    )?;
                } else {
                    out.info(&format!(
                        "qs_out > meta package {} resolved",
                        m.name
                    ));
                }
            }
        }

        if cfg.build.use_rpath_fix {
            crate::elfpatch::fix_rpaths(
                &item.target_dir,
                Path::new(&cfg.qs_root_dir),
                Path::new(&cfg.sysroot),
                libdb,
                out
            )?;
        }

        for name in [
            "qs_build.toml",
            "qs_bin.toml",
            "qs_meta.toml",
            "manifest.toml"
        ] {
            let src_m = item.unpack_dir.join(name);
            if src_m.exists() {
                fs::copy(&src_m, item.target_dir.join(name))?;
                break;
            }
        }

        let src_services = item.unpack_dir.join("services");
        if src_services.exists() && src_services.is_dir() {
            out.info(&format!(
                "qs_out > copying services for {}",
                m.name
            ));
            let dst_services = item.target_dir.join("services");
            fs::create_dir_all(&dst_services)?;
            for entry in fs::read_dir(&src_services)? {
                let entry = entry?;
                if entry.path().is_file() {
                    fs::copy(
                        entry.path(),
                        dst_services.join(entry.file_name())
                    )?;
                }
            }
        }

        let _ = fs::remove_dir_all(item.unpack_dir.join(".qs_home"));

        out.succ(&format!(
            "qs_out > {} {} -> {}",
            m.name,
            m.version,
            item.target_dir.display()
        ));
    }

    Ok(())
}

pub(crate) fn compute_relative(
    from: &Path,
    to: &Path
) -> PathBuf {
    let from_dir = from.parent().unwrap_or(Path::new("/"));
    let from_comps: Vec<_> = from_dir.components().collect();
    let to_comps: Vec<_> = to.components().collect();
    let common = from_comps
        .iter()
        .zip(to_comps.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let ups = from_comps.len() - common;
    let mut result = PathBuf::new();
    for _ in 0..ups {
        result.push("..");
    }
    for c in &to_comps[common..] {
        result.push(c.as_os_str());
    }
    result
}

pub fn qs_nlink(
    plan: &[&InstallLoop],
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    for item in plan {
        active_version(&item.target_dir, cfg, out)?;
        write_install_marker(item)?;
    }
    Ok(())
}

fn write_install_marker(
    item: &InstallLoop
) -> Result<()> {
    let marker = item.target_dir.join(".qs_installed");
    let mut content = String::new();
    for (k, &v) in &item.entry.flags {
        content.push_str(&format!("{}={}\n", k, v));
    }
    fs::write(&marker, content)
        .with_context(|| {
            format!("marker > failed to write {}", marker.display())
        })?;
    Ok(())
}

pub fn is_built_complete(
    item: &InstallLoop
) -> bool {
    let marker = item.target_dir.join(".qs_installed");
    let Ok(content) = fs::read_to_string(&marker) else {
        return false;
    };

    let mut stored: HashMap<String, bool> = HashMap::new();
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=') {
            stored.insert(k.to_string(), v == "true");
        }
    }

    if stored.len() != item.entry.flags.len() {
        return false;
    }
    for (k, &v) in &item.entry.flags {
        if stored.get(k).copied() != Some(v) {
            return false;
        }
    }
    true
}

fn detect_strip_level(
    patch: &Path,
    src_dir: &Path
) -> Result<u8> {
    for level in [1, 0] {
        let patch_in = fs::File::open(patch)?;
        let status = std::process::Command::new("patch")
            .arg(format!("-p{}", level))
            .arg("--dry-run")
            .arg("--batch")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .stdin(patch_in)
            .current_dir(src_dir)
            .status()?;

        if status.success() {
            return Ok(level);
        }
    }
    Ok(1)
}

fn apply_patches(
    unpack_dir: &Path,
    src_dir: &Path,
    out: &Output
) -> Result<()> {
    let patches_dir = unpack_dir.join("patches");

    if !patches_dir.exists() || !patches_dir.is_dir() {
        out.debug("patches dir is empty...");
        return Ok(());
    }

    let mut patches: Vec<PathBuf> = fs::read_dir(&patches_dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();

    patches.sort();

    for patch in patches {
        let patch_name = patch
            .file_name()
            .unwrap()
            .to_string_lossy();

        out.info(&format!(
            "patch > applying - {}",
            patch_name
        ));

        let strip_level = detect_strip_level(&patch, src_dir)?;
        let patch_in = fs::File::open(&patch)?;

        let status = std::process::Command::new("patch")
            .arg(format!("-p{}", strip_level))
            .arg("--batch")
            .stdin(patch_in)
            .current_dir(src_dir)
            .status()
            .with_context(|| {
                format!("failed to run patch for {}", patch.display())
            })?;

        if !status.success() {
            anyhow::bail!("patch failed: {}", patch.display());
        }
    }

    Ok(())
}

pub fn active_version(
    install_dir: &Path,
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    let base_dir = install_dir
        .parent()
        .context("invalid package install path")?;

    let current = base_dir.join("qs_current");
    let bin_dir = Path::new(&cfg.sysroot).join("usr/bin");

    if current.exists() || current.symlink_metadata().is_ok() {
        if let Ok(old_target) = fs::read_link(&current) {
            let resolved = if old_target.is_absolute() {
                old_target
            } else {
                base_dir.join(&old_target)
            };
            unlink_bins(&resolved.join("bin"), &bin_dir);
        }
        let _ = fs::remove_file(&current);
    }

    let version_name = install_dir
        .file_name()
        .context("install_dir has no filename")?;
    symlink(version_name, &current)
        .with_context(|| {
            format!("failed to symlink {}", current.display())
        })?;

    let new_bin_dir = install_dir.join("bin");
    if new_bin_dir.exists() && new_bin_dir.is_dir() {
        if !bin_dir.exists() {
            fs::create_dir_all(&bin_dir)?;
        }
        for entry in fs::read_dir(&new_bin_dir)? {
            let entry = entry?;
            let src_bin = entry.path();
            if src_bin.is_file() {
                let dst_link = bin_dir.join(entry.file_name());
                let _ = fs::remove_file(&dst_link);

                let target = compute_relative(&dst_link, &src_bin);
                symlink(&target, &dst_link).with_context(|| {
                    format!(
                        "link > failed to symlink {} -> {}",
                        dst_link.display(),
                        target.display()
                    )
                })?;

                out.warn(&format!(
                    "link > {} --> {}",
                    dst_link.display(),
                    target.display()
                ));
            }
        }
    }

    Ok(())
}

pub fn unlink_bins(
    old_bin_dir: &Path,
    bin_dir: &Path
) {
    if let Ok(entries) = fs::read_dir(old_bin_dir) {
        for entry in entries.flatten() {
            let link_path = bin_dir.join(entry.file_name());
            if link_path.symlink_metadata().is_ok() {
                let _ = fs::remove_file(link_path);
            }
        }
    }
}

fn extract_src_archive(
    archive_path: &Path,
    unpack_dir: &Path,
    out: &Output
) -> Result<()> {
    let extract_tmp = unpack_dir.join("src_extract");
    let _ = fs::remove_dir_all(&extract_tmp);
    fs::create_dir_all(&extract_tmp)?;

    out.debug(&format!(
        "qs_fetch > extracting {}",
        archive_path.display()
    ));

    let status = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(&extract_tmp)
        .status()
        .with_context(|| {
            format!(
                "qs_fetch > failed to spawn tar for {}",
                archive_path.display()
            )
        })?;

    if !status.success() {
        bail!(
            "qs_fetch > tar exited with error while extracting {}",
            archive_path.display()
        );
    }

    let entries: Vec<PathBuf> = fs::read_dir(&extract_tmp)?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    let target_src = unpack_dir.join("src");
    let _ = fs::remove_dir_all(&target_src);

    if entries.len() == 1 && entries[0].is_dir() {
        fs::rename(&entries[0], &target_src)?;
        let _ = fs::remove_dir_all(&extract_tmp);
    } else {
        fs::rename(&extract_tmp, &target_src)?;
    }

    Ok(())
}

fn parse_install_target(raw: &str) -> InstallTarget {
    let path = Path::new(raw);
    if raw.ends_with(".qsp") && path.exists() {
        return InstallTarget::LocalFile(path.to_path_buf());
    }
    if let Some(name) = raw.strip_prefix("rbin@") {
        return InstallTarget::Repo {
            name: name.to_string(),
            prefer_bin: true,
            ignore_flags: true,
            ver_req: None
        };
    }
    if let Some(name) = raw.strip_prefix("bin@") {
        return InstallTarget::Repo {
            name: name.to_string(),
            prefer_bin: true,
            ignore_flags: false,
            ver_req: None
        };
    }
    InstallTarget::Repo {
        name: raw.to_string(),
        prefer_bin: false,
        ignore_flags: false,
        ver_req: None
    }
}

struct ResolveCtx<'a> {
    qs_root: &'a Path,
    cfg: &'a MainConfig,
    qsf: &'a QsQsf,
    out: &'a Output,
    cached_index: Option<RepoIndex>,
    visited: HashSet<String>,
    visiting_build: HashSet<String>,
    visited_all: HashSet<String>,
    forced_flags: HashMap<String, HashMap<String, bool>>,
    plan: Vec<InstallLoop>
}

impl<'a> ResolveCtx<'a> {
    fn ensure_index(&mut self) -> Result<&RepoIndex> {
        if self.cached_index.is_none() {
            let db_path = self.qs_root.join("db/amalgam.db.zst");
            if !db_path.exists() {
                bail!(
                    "qs_think > database not found at {}, run 'qs -g' first",
                    db_path.display()
                );
            }
            self.cached_index = Some(
                RepoIndex::load_from_zst(&db_path)?
            );
        }
        Ok(self.cached_index.as_ref().unwrap())
    }

    fn register_flag_reqs(
        &mut self,
        pkg_name: &str,
        reqs: &HashMap<String, bool>,
        requester: &str
    ) -> Result<()> {
        if reqs.is_empty() {
            return Ok(());
        }

        let pkg_reqs = self
            .forced_flags
            .entry(pkg_name.to_string())
            .or_default();
        for (flag, &val) in reqs {
            if let Some(&existing_val) = pkg_reqs.get(flag) {
                if existing_val != val {
                    let sign_old = if existing_val { "+" } else { "-" };
                    let sing_new = if val { "+" } else { "-" };
                    bail!(
                        "qs_think > flag conflict on '{}': previous requirement wants '{}{}', but '{}' requires '{}{}'",
                        pkg_name,
                        sign_old,
                        flag,
                        requester,
                        sing_new,
                        flag
                    );
                }
            } else {
                pkg_reqs.insert(flag.clone(), val);
            }
        }

        if let Some(planned) = self
            .plan
            .iter_mut()
            .find(|item| item.entry.manifest.name == pkg_name)
        {
            for (flag, &val) in reqs {
                if planned.entry.manifest.use_flags.contains_key(flag) {
                    planned.entry.flags.insert(flag.clone(), val);
                }
            }
            planned.use_args = planned
                .entry
                .manifest
                .resolve_args(&planned.entry.flags);
        }

        Ok(())
    }

    fn resolve_target(
        &mut self,
        target: InstallTarget,
        req_flags: &HashMap<String, bool>,
        requester: &str,
        is_dependency: bool,
        is_build_dep: bool
    ) -> Result<usize> {
        let (qsp_path, repo_label, ignore_flags, prefer_bin) = match target {
            InstallTarget::LocalFile(p) => {
                (p, "local".to_string(), false, false)
            }
            InstallTarget::Repo {
                name,
                prefer_bin,
                ignore_flags,
                ver_req
            } => {
                self.register_flag_reqs(&name, req_flags, requester)?;

                let spec_check = DevSpec {
                    name: name.clone(),
                    required_flags: self
                        .forced_flags
                        .get(&name)
                        .cloned()
                        .unwrap_or_default(),
                    ver_req: ver_req.clone()
                };

                if is_dependency
                    && is_pkg_satisfied(
                        self.qs_root,
                        &spec_check,
                        self.cfg,
                        self.qsf
                    )
                {
                    self.out.debug(&format!(
                        "qs_think > dependency '{}' already satisfied",
                        name
                    ));
                    return Ok(0);
                }

                if let Some(existing) = self
                    .plan
                    .iter()
                    .find(|item| item.entry.manifest.name == name)
                {
                    return Ok(existing.wave);
                }

                let qsp_rel_path = {
                    let index = self.ensure_index()?;
                    let found = index
                        .find_qsp(&name, prefer_bin, ver_req.as_ref())
                        .or_else(|| {
                            if is_dependency && prefer_bin {
                                index.find_qsp(&name, false, ver_req.as_ref())
                            } else {
                                None
                            }
                        })
                        .or_else(|| {
                            index.find_meta(&name, ver_req.as_ref())
                        });

                    let entry = found.with_context(|| {
                        format!(
                            "qs_think > package '{}' not found in db (tried: source, binary, meta)",
                            name
                        )
                    })?;
                    entry.qsp_rel_path.clone()
                };

                let downloaded = fetch_qsp(
                    &qsp_rel_path,
                    self.cfg,
                    self.out
                )?;
                (
                    downloaded,
                    "amalgam".to_string(),
                    ignore_flags,
                    prefer_bin
                )
            }
        };

        let (unpack_dir, manifest) = unpack_qsp(
            &qsp_path,
            self.cfg,
            self.out
        )?;
        let pkg_name = manifest.name.clone();

        self.register_flag_reqs(&pkg_name, req_flags, requester)?;

        if let Some(existing) = self
            .plan
            .iter()
            .find(|item| item.entry.manifest.name == pkg_name)
        {
            return Ok(existing.wave);
        }

        if self.visited_all.contains(&pkg_name) {
            if is_build_dep
                || self.visiting_build.contains(&pkg_name)
            {
                bail!(
                    "qs_think > hard build cycle detected involving '{}'",
                    pkg_name
                );
            }
            self.out.debug(&format!(
                "qs_think > soft runtime cycle broken on '{}'",
                pkg_name
            ));
            return Ok(0);
        }

        self.visited_all.insert(pkg_name.clone());
        if is_build_dep {
            self.visiting_build.insert(pkg_name.clone());
        }

        let built_flags: HashMap<String, bool> = manifest
            .use_flags
            .iter()
            .map(|(k, rule)| (k.clone(), rule.default))
            .collect();

        let mut flags = if ignore_flags {
            built_flags.clone()
        } else {
            manifest.resolve_flags(self.cfg, self.qsf)
        };

        if !ignore_flags {
            if let Some(forced) = self.forced_flags.get(&pkg_name) {
                for (flag, &val) in forced {
                    if !manifest.use_flags.contains_key(flag) {
                        bail!(
                            "qs_think > package '{}' does not support required qsf '{}'",
                            pkg_name,
                            flag
                        );
                    }
                    flags.insert(flag.clone(), val);
                }
            }
        }

        if prefer_bin
            && !ignore_flags
            && matches!(manifest.source, Type::Binary { .. })
        {
            let mut conflicts = Vec::new();

            for (flag, &built_val) in &built_flags {
                if let Some(&wanted_val) = flags.get(flag) {
                    if built_val != wanted_val {
                        let sign_wanted = if wanted_val { "+" } else { "-" };
                        let sign_built = if built_val { "+" } else { "-" };
                        conflicts.push(format!(
                            "{}{} (binary built with {}{})",
                            sign_wanted,
                            flag,
                            sign_built,
                            flag
                        ));
                    }
                }
            }

            if !conflicts.is_empty() {
                bail!(
                    "qs_think > binary package '{}' conflicts with your qsf: {}\n  hint: use 'rbin@{}' to ignore flag checks, install source 'qs -i {}', or update qsf.toml",
                    pkg_name,
                    conflicts.join(", "),
                    pkg_name,
                    pkg_name
                );
            }
        }

        let deps = collect_all_deps(&manifest, &flags, prefer_bin)?;
        let mut my_wave = 0usize;

        for (dep_spec, dep_is_build) in deps {
            let dep_target = InstallTarget::Repo {
                name: dep_spec.name,
                prefer_bin,
                ignore_flags,
                ver_req: dep_spec.ver_req
            };

            let dep_wave = self.resolve_target(
                dep_target,
                &dep_spec.required_flags,
                &pkg_name,
                true,
                dep_is_build
            )?;
            my_wave = my_wave.max(dep_wave + 1);
        }

        self.visiting_build.remove(&pkg_name);
        self.visited.insert(pkg_name);

        let (action, old_ver) = detect_action(self.qs_root, &manifest);
        let use_args = manifest.resolve_args(&flags);
        let target_dir = manifest.install_dir(self.qs_root)?;

        let entry = StrEntry {
            manifest,
            action,
            old_ver,
            repo: repo_label,
            flags
        };

        self.plan.push(InstallLoop {
            qsp_path,
            unpack_dir,
            target_dir,
            entry,
            use_args,
            wave: my_wave
        });

        Ok(my_wave)
    }
}

fn is_pkg_satisfied(
    qs_root: &Path,
    spec: &DevSpec,
    cfg: &MainConfig,
    qsf: &QsQsf
) -> bool {
    let candidates = [
        qs_root.join("programs").join(&spec.name),
        qs_root.join("programs/libs").join(&spec.name),
        qs_root.join("programs/system").join(&spec.name)
    ];

    let Some(pkg_base) = candidates
        .into_iter()
        .find(|d| d.is_dir())
    else {
        return false;
    };

    let current = pkg_base.join("qs_current");
    let Ok(active_link) = fs::read_link(&current) else {
        return false;
    };
    let active = if active_link.is_absolute() {
        active_link
    } else {
        pkg_base.join(&active_link)
    };
    if !active.is_dir() {
        return false;
    }

    let Some(ver_name) = active
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
    else {
        return false;
    };

    if let Some(ref req) = spec.ver_req {
        if !match_version(&ver_name, req) {
            return false;
        }
    }

    if spec.required_flags.is_empty() {
        return true;
    }

    let manifest_path = [
        "qs_build.toml",
        "qs_bin.toml",
        "qs_meta.toml",
        "manifest.toml"
    ]
        .iter()
        .map(|name| active.join(name))
        .find(|p| p.exists());

    let Some(m_path) = manifest_path else {
        return false;
    };
    let Ok(installed_manifest) = Manifest::load_manifest(&m_path) else {
        return false;
    };

    let active_flags = installed_manifest.resolve_flags(cfg, qsf);
    spec.required_flags
        .iter()
        .all(|(req_flag, &req_val)| {
            active_flags.get(req_flag).copied() == Some(req_val)
        })
}

fn collect_all_deps(
    manifest: &Manifest,
    flags: &HashMap<String, bool>,
    prefer_bin: bool
) -> Result<Vec<(DevSpec, bool)>> {
    let mut raw_list: Vec<(String, bool)> = Vec::new();

    for dep in &manifest.deps {
        if !raw_list.iter().any(|(d, _)| d == dep) {
            raw_list.push((dep.clone(), false));
        }
    }

    if !prefer_bin {
        for bdep in &manifest.build_deps {
            if let Some(existing) = raw_list
                .iter_mut()
                .find(|(d, _)| d == bdep)
            {
                existing.1 = true;
            } else {
                raw_list.push((bdep.clone(), true));
            }
        }
    }

    for (flag_name, &is_enabled) in flags {
        if is_enabled {
            if let Some(rule) = manifest.use_flags.get(flag_name) {
                for fdep in &rule.deps {
                    if !raw_list.iter().any(|(d, _)| d == fdep) {
                        raw_list.push((fdep.clone(), false));
                    }
                }
            }
        }
    }

    let mut specs = Vec::with_capacity(raw_list.len());
    for (raw, is_build) in raw_list {
        specs.push((parse_dep_spec(&raw)?, is_build));
    }
    Ok(specs)
}
