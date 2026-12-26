use std::{
    fs,
    os::unix::fs::symlink,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::{
    Context,
    Result
};
use crate::output::Output;

pub fn musl_arch() -> String {
    let arch = std::env::consts::ARCH;
    match arch {
        "x86" => "i386".to_string(),
        _ => arch.to_string()
    }
}

pub fn loader_name() -> String {
    format!("ld-musl-{}.so.1", musl_arch())
}

pub fn refresh(
    qs_root: &Path,
    cfg: &crate::config::MainConfig,
    out: &Output
) -> Result<()> {
    if cfg.build.use_musl_path {
        write_path_file(qs_root, cfg, out)?;
    }
    if cfg.build.use_loader_symlink {
        ensure_loader_symlink(qs_root, cfg, out)?;
    }
    Ok(())
}

fn resolve_paths(cfg: &crate::config::MainConfig) -> (PathBuf, PathBuf) {
    let sysroot = Path::new(&cfg.sysroot);
    let path_rel = if cfg.build.musl_path_dir.is_empty() {
        "etc"
    } else {
        cfg.build.musl_path_dir.trim_start_matches('/')
    };
    let symlink_rel = if cfg.build.loader_symlink_dir.is_empty() {
        "lib"
    } else {
        cfg.build.loader_symlink_dir.trim_start_matches('/')
    };
    (sysroot.join(path_rel), sysroot.join(symlink_rel))
}

fn write_path_file(
    qs_root: &Path,
    cfg: &crate::config::MainConfig,
    out: &Output
) -> Result<()> {
    let dirs = collect_lib_dirs(qs_root)?;
    if dirs.is_empty() {
        out.debug("musl > no active package lib dirs found");
        return Ok(());
    }

    let (path_dir, _) = resolve_paths(cfg);
    if !path_dir.exists() {
        out.warn(&format!(
            "musl > dir '{}' does not exist, skipping path file",
            path_dir.display()
        ));
        return Ok(());
    }

    let sysroot = Path::new(&cfg.sysroot);
    let path_file = path_dir.join(format!(
        "ld-musl-{}.path",
        musl_arch()
    ));
    let tmp = path_file.with_extension("path.tmp");

    let mut content = String::new();
    for d in &dirs {
        let stripped = d.strip_prefix(sysroot).unwrap_or(d);
        content.push('/');
        content.push_str(&stripped.to_string_lossy());
        content.push('\n');
    }

    fs::write(&tmp, &content)
        .with_context(|| {
            format!("musl > failed to write {}", tmp.display())
        })?;
    fs::rename(&tmp, &path_file)
        .with_context(|| {
            format!(
                "musl > failed to move {} -> {}",
                tmp.display(),
                path_file.display()
            )
        })?;

    out.debug(&format!(
        "musl > wrote {} ({} dirs)",
        path_file.display(),
        dirs.len()
    ));
    Ok(())
}

fn ensure_loader_symlink(
    qs_root: &Path,
    cfg: &crate::config::MainConfig,
    out: &Output
) -> Result<()> {
    let loader = loader_name();
    let real_loader = qs_root
        .join("programs/system/musl/qs_current/lib")
        .join(&loader);

    if !real_loader.exists() {
        out.debug(&format!(
            "musl > loader not installed yet at {}, skipping symlink",
            real_loader.display()
        ));
        return Ok(());
    }

    let (_, symlink_dir) = resolve_paths(cfg);
    if !symlink_dir.exists() {
        out.warn(&format!(
            "musl > symlink dir '{}' does not exist, skipping",
            symlink_dir.display()
        ));
        return Ok(());
    }

    let link_path = symlink_dir.join(&loader);
    if link_path.symlink_metadata().is_ok() {
        let _ = fs::remove_file(&link_path);
    }

    let target = crate::qsp::compute_relative(&link_path, &real_loader);
    symlink(&target, &link_path)
        .with_context(|| {
            format!(
                "musl > failed to symlink {} -> {}",
                link_path.display(),
                target.display()
            )
        })?;

    out.debug(&format!(
        "musl > symlink {} -> {}",
        link_path.display(),
        target.display()
    ));
    Ok(())
}

fn collect_lib_dirs(
    qs_root: &Path
) -> Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for category in [
        "programs/libs",
        "programs/system",
        "programs"
    ] {
        let cat_dir = qs_root.join(category);
        let Ok(entries) = fs::read_dir(&cat_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let pkg_dir = entry.path();
            let name = entry.file_name();
            if category == "programs"
                && (name == "libs" || name == "system")
            {
                continue;
            }
            let current = pkg_dir.join("qs_current");
            if !current.exists() {
                continue;
            }
            for sub in ["lib", "lib64"] {
                let d = current.join(sub);
                if d.is_dir() {
                    dirs.push(d);
                }
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    Ok(dirs)
}
