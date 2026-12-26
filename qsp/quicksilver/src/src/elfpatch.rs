use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::Result;
use crate::{
    libdb::{
        LibIndex,
        is_dynamic,
        read_needed,
        read_soname
    },
    output::Output
};

pub fn fix_rpaths(
    target_dir: &Path,
    qs_root: &Path,
    sysroot: &Path,
    libdb: &LibIndex,
    out: &Output
) -> Result<()> {
    let elfs = collect_elfs(target_dir)?;
    if elfs.is_empty() {
        return Ok(());
    }

    let self_libs = scan_self_libs(target_dir);
    let Some(self_current) = target_dir
        .parent()
        .map(|p| p.join("qs_current"))
    else {
        out.warn("elfpatch > cannot compute self current path");
        return Ok(());
    };
    let self_lib = self_current.join("lib");
    let self_lib64 = self_current.join("lib64");
    let has_lib64 = target_dir.join("lib64").is_dir();

    let format_path = |host_path: &Path| -> String {
        let stripped = host_path.strip_prefix(sysroot).unwrap_or(host_path);
        format!("/{}", stripped.display())
    };

    let self_lib_str = format_path(&self_lib);
    let self_lib64_str = if has_lib64 {
        Some(format_path(&self_lib64))
    } else {
        None
    };

    let qs_root_stripped = {
        let stripped = qs_root.strip_prefix(sysroot).unwrap_or(qs_root);
        format!("/{}", stripped.display())
    };

    let results = oxipatch::batch::patch_many(&elfs, |f| {
        let path = f.path.as_ref().unwrap();
        if !is_dynamic(path) {
            return Ok(());
        }

        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name == "libc.so" || file_name.starts_with("ld-musl-") {
            return Ok(());
        }
        
        let needed = read_needed(path).unwrap_or_default();

        let mut parts: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        for soname in &needed {
            let provider: Option<String> = if self_libs.contains(soname) {
                Some(self_lib_str.clone())
            } else {
                libdb.find(soname).map(|p| {
                    let host = Path::new(p);
                    let stripped = host.strip_prefix(sysroot).unwrap_or(host);
                    format!("/{}", stripped.display())
                })
            };
            if let Some(p) = provider {
                if seen.insert(p.clone()) {
                    parts.push(p);
                }
            }
        }

        if seen.insert(self_lib_str.clone()) {
            parts.push(self_lib_str.clone());
        }
        if let Some(ref l64) = self_lib64_str {
            if seen.insert(l64.clone()) {
                parts.push(l64.clone());
            }
        }

        let _ = &qs_root_stripped;

        if !parts.is_empty() {
            f.set_rpath(&parts.join(":"), false)?;
        }
        Ok(())
    });

    let mut fixed = 0usize;
    let mut failed = 0usize;
    for res in results {
        match res {
            Ok(_) => fixed += 1,
            Err(e) => {
                failed += 1;
                out.warn(&format!("elfpatch > failed: {}", e));
            }
        }
    }

    if fixed > 0 || failed > 0 {
        out.info(&format!(
            "elfpatch > fixed={} failed={}",
            fixed,
            failed
        ));
    }
    Ok(())
}

fn collect_elfs(
    root: &Path
) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    walk(root, &mut out)?;
    Ok(out)
}

fn walk(
    root: &Path,
    out: &mut Vec<PathBuf>
) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            walk(&entry.path(), out)?;
        } else if ft.is_file() && is_elf(&entry.path()) {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn is_elf(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && magic == *b"\x7fELF"
}

fn scan_self_libs(
    target_dir: &Path
) -> HashSet<String> {
    let mut sonames = HashSet::new();
    for sub in ["lib", "lib64"] {
        let lib_dir = target_dir.join(sub);
        if !lib_dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&lib_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.contains(".so") {
                continue;
            }
            let soname = read_soname(&path).unwrap_or(name);
            sonames.insert(soname);
        }
    }
    sonames
}
