use std::{
    fs,
    io::{
        self,
        Read,
        Write
    },
    path::{
        Path,
        PathBuf
    },
    collections::{
        BTreeMap,
        HashMap
    },
    cmp::Ordering
};
use anyhow::{
    Result,
    Context,
    bail
};
use serde::{
    Deserialize,
    Serialize
};
use crate::{
    config::MainConfig,
    output::Output,
    pkg::{
        Manifest,
        Type
    },
    vercmp::vercmp
};
use owo_colors::OwoColorize;

#[derive(Serialize, Deserialize, Default)]
pub struct RepoIndex {
    #[serde(default)]
    pub packages: Vec<RepoEntry>
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RepoEntry {
    pub name: String,
    pub version: String,
    pub level: u8,
    pub kind: String,
    pub arch: Option<String>,
    pub qsp_rel_path: String,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub build_deps: Vec<String>,
    #[serde(default, rename = "use")]
    pub use_flags: HashMap<String, crate::pkg::UseRule>
}

impl RepoIndex {
    pub fn load_from_zst(
        db_path: &Path
    ) -> Result<Self> {
        let file = fs::File::open(db_path)
            .with_context(|| {
                format!(
                    "repo > failed to open db {}",
                    db_path.display()
                )
            })?;

        let mut decoder = zstd::stream::read::Decoder::new(file)
            .context("repo > failed to init zstd decoder")?;

        let mut toml_str = String::new();
        decoder.read_to_string(&mut toml_str)?;

        let index: Self = toml::from_str(&toml_str)
            .context("repo > failed to parse amalgam.db.zst")?;

        Ok(index)
    }

    pub fn save_to_zst(
        &self,
        db_path: &Path
    ) -> Result<()> {
        let toml_str = toml::to_string_pretty(self)
            .context("repo > failed to serialize index to toml")?;

        let file = fs::File::create(db_path)
            .with_context(|| {
                format!(
                    "repo > failed to create {}",
                    db_path.display()
                )
            })?;

        let mut encoder = zstd::stream::write::Encoder::new(file, 3)
            .context("repo > failed to init zstd encoder")?;

        encoder.write_all(toml_str.as_bytes())?;
        encoder.finish()?;
        Ok(())
    }

    pub fn find_qsp_kind(
        &self,
        name: &str,
        kind: &str,
        ver_req: Option<&crate::qsp::VersionReq>
    ) -> Option<&RepoEntry> {
        let host_arch = std::env::consts::ARCH;
        let is_bin_kind = kind == "qbin";

        let mut matches: Vec<&RepoEntry> = self
            .packages
            .iter()
            .filter(|p| p.name == name && p.kind == kind)
            .filter(|p| {
                if is_bin_kind {
                    p.arch.as_deref() == Some(host_arch)
                } else {
                    true
                }
            })
            .filter(|p| {
                ver_req
                    .map(|req| {
                        crate::qsp::match_version(&p.version, req)
                    })
                    .unwrap_or(true)
            })
            .collect();

        matches.sort_by(|a, b| vercmp(&a.version, &b.version));
        matches.last().copied()
    }

    pub fn find_qsp(
        &self,
        name: &str,
        prefer_bin: bool,
        ver_req: Option<&crate::qsp::VersionReq>
    ) -> Option<&RepoEntry> {
        let kind = if prefer_bin { "qbin" } else { "qsrc" };
        self.find_qsp_kind(name, kind, ver_req)
    }

    pub fn find_meta(
        &self,
        name: &str,
        ver_req: Option<&crate::qsp::VersionReq>
    ) -> Option<&RepoEntry> {
        self.find_qsp_kind(name, "qmet", ver_req)
    }
}

pub fn load_qsm(
    qs_root: &Path
) -> Result<Vec<String>> {
    let qsm_path = qs_root.join("qsm");
    if !qsm_path.exists() {
        bail!(
            "qsm > file '{}' not found, create it and add at least one repository URL",
            qsm_path.display()
        );
    }

    let content = fs::read_to_string(&qsm_path)
        .with_context(|| {
            format!("qsm > failed to read {}", qsm_path.display())
        })?;

    let mirrors: Vec<String> = content
        .lines()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_end_matches('/').to_string())
        .collect();

    if mirrors.is_empty() {
        bail!(
            "qsm > no active URLs found in {}",
            qsm_path.display()
        );
    }

    Ok(mirrors)
}

pub fn sync_db(
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    let qs_root = Path::new(&cfg.qs_root_dir);
    let mirrors = load_qsm(qs_root)?;

    let db_dir = qs_root.join("db");
    fs::create_dir_all(&db_dir)?;

    let dest_path = db_dir.join("amalgam.db.zst");
    let part_path = db_dir.join("amalgam.db.zst.part");

    for mirror in &mirrors {
        let db_url = format!("{}/amalgam.db.zst", mirror);
        out.info(&format!("getdb > trying {}...", db_url));

        let Ok(responce) = ureq::get(&db_url).call() else {
            out.warn(&format!(
                "getdb > mirror unreachable: {}",
                mirror
            ));
            continue;
        };

        let mut reader = responce.into_body().into_reader();
        let mut out_file = fs::File::create(&part_path)?;
        if io::copy(&mut reader, &mut out_file).is_err() {
            out.warn(&format!(
                "getdb > download interrupted from {}",
                mirror
            ));
            let _ = fs::remove_file(&part_path);
            continue;
        }
        drop(out_file);

        match RepoIndex::load_from_zst(&part_path) {
            Ok(index) => {
                fs::rename(&part_path, &dest_path)?;
                out.succ(&format!(
                    "getdb > amalgam.db.zst updated from {} ({} qsp's)",
                    mirror,
                    index.packages.len()
                ));
                return Ok(());
            }
            Err(_) => {
                out.warn(&format!(
                    "getdb > corrupted db from {}, trying next mirror",
                    mirror
                ));
                let _ = fs::remove_file(&part_path);
            }
        }
    }
    bail!("getdb > failed to sync amalgam.db.zst from all qsm mirrors");
}

pub fn fetch_qsp(
    qsp_rel_path: &str,
    cfg: &MainConfig,
    out: &Output
) -> Result<PathBuf> {
    let qs_root = Path::new(&cfg.qs_root_dir);
    let mirrors = load_qsm(qs_root)?;

    let work_dir = if cfg.in_ram {
        PathBuf::from("/tmp/quicksilver/work_dir")
    } else {
        qs_root.join("work_dir")
    };
    let qsp_cache = work_dir.join("qsp_downloads");
    fs::create_dir_all(&qsp_cache)?;

    let file_name = Path::new(qsp_rel_path)
        .file_name()
        .context("repo > invalid qsp_rel_path in index")?;
    let dest_path = qsp_cache.join(file_name);
    let part_path = qsp_cache.join(format!(
        "{}.part",
        file_name.to_string_lossy()
    ));
    let clean_rel = qsp_rel_path.trim_start_matches('/');

    for mirror in &mirrors {
        let url = format!("{}/{}", mirror, clean_rel);
        out.info(&format!("repo > fetching {}...", url));

        let Ok(responce) = ureq::get(&url).call() else {
            out.warn(&format!(
                "repo > mirror unreachable: {}",
                mirror
            ));
            continue;
        };

        let mut reader = responce.into_body().into_reader();
        let mut out_file = fs::File::create(&part_path)?;
        if io::copy(&mut reader, &mut out_file).is_err() {
            out.warn(&format!(
                "repo > interrupted download from {}",
                mirror
            ));
            let _ = fs::remove_file(&part_path);
            continue;
        }
        drop(out_file);

        fs::rename(&part_path, &dest_path)?;
        return Ok(dest_path);
    }

    bail!(
        "repo > failed to download '{}' from all qsm mirrors",
        qsp_rel_path
    );
}

fn get_installed_version(
    qs_root: &Path,
    pkg_name: &str,
    level: u8
) -> Option<String> {
    let base = match level {
        0 => qs_root.join("programs"),
        1 => qs_root.join("programs/libs"),
        2 => qs_root.join("programs/system"),
        _ => qs_root.join("programs")
    }
    .join(pkg_name);

    let current = base.join("qs_current");
    let target = fs::read_link(&current).ok()?;
    target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
}

pub fn search_db(
    queries: &[String],
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    let qs_root = Path::new(&cfg.qs_root_dir);
    let db_path = qs_root.join("db/amalgam.db.zst");

    if !db_path.exists() {
        bail!(
            "search > database not found at {}, run 'qs -g' first",
            db_path.display()
        );
    }

    let index = RepoIndex::load_from_zst(&db_path)?;
    let lower_queries: Vec<String> = queries
        .iter()
        .map(|q| q.to_ascii_lowercase())
        .collect();

    let mut grouped: BTreeMap<(String, String), Vec<&RepoEntry>> =
        BTreeMap::new();

    for entry in &index.packages {
        let name_low = entry.name.to_ascii_lowercase();
        let matched = lower_queries
            .iter()
            .any(|q| name_low.contains(q));

        if matched {
            grouped
                .entry((entry.name.clone(), entry.kind.clone()))
                .or_default()
                .push(entry);
        }
    }

    if grouped.is_empty() {
        out.warn(&format!(
            "search > no packages found matching '{}'",
            queries.join(" ")
        ));
        return Ok(());
    }

    println!();
    for ((name, kind), mut entries) in grouped {
        entries.sort_by(|a, b| vercmp(&a.version, &b.version));
        let latest = entries.last().unwrap();

        let versions_str: Vec<String> = entries
            .iter()
            .map(|e| e.version.clone())
            .collect();

        let installed_tag = match get_installed_version(
            qs_root,
            &name,
            latest.level
        ) {
            Some(inst_ver) => format!(" [installed: {}]", inst_ver)
                .green()
                .bold()
                .to_string(),
            None => String::new()
        };

        let kind_badge = match kind.as_str() {
            "qbin" => "qbin".cyan().to_string(),
            "qmet" => "qmet".yellow().to_string(),
            _ => "qsrc".green().to_string()
        };

        println!(
            "  [ {} ] {} ({}){}",
            kind_badge,
            name.bold(),
            versions_str.join(", "),
            installed_tag
        );
    }
    println!();

    Ok(())
}

pub fn collect_updates(
    cfg: &MainConfig,
    out: &Output
) -> Result<Vec<String>> {
    let qs_root = Path::new(&cfg.qs_root_dir);
    let db_path = qs_root.join("db/amalgam.db.zst");

    if !db_path.exists() {
        bail!(
            "update > database not found at {}, run 'qs -g' first",
            db_path.display()
        );
    }

    let index = RepoIndex::load_from_zst(&db_path)?;
    let categories = [
        qs_root.join("programs"),
        qs_root.join("programs/libs"),
        qs_root.join("programs/system")
    ];

    let mut to_update = Vec::new();

    for cat_dir in &categories {
        if !cat_dir.exists() || !cat_dir.is_dir() {
            continue;
        }

        for entry in fs::read_dir(cat_dir)? {
            let entry = entry?;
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

            let current_link = pkg_dir.join("qs_current");
            let Ok(active_path) = fs::read_link(&current_link) else {
                continue;
            };
            let active_dir = if active_path.is_absolute() {
                active_path
            } else {
                pkg_dir.join(&active_path)
            };
            let Some(current_ver) = active_dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
            else {
                continue;
            };

            let installed_kind: Option<&str> = [
                "qs_build.toml",
                "qs_bin.toml",
                "qs_meta.toml",
                "manifest.toml"
            ]
            .iter()
            .map(|n| active_dir.join(n))
            .find(|p| p.exists())
            .and_then(|p| Manifest::load_manifest(&p).ok())
            .map(|m| match m.source {
                Type::Source { .. } => "qsrc",
                Type::Binary { .. } => "qbin",
                Type::Meta { .. } => "qmet"
            });

            let repo_entry = match installed_kind {
                Some(kind) => index.find_qsp_kind(&pkg_name, kind, None),
                None => index.find_qsp(&pkg_name, false, None)
            };

            if let Some(repo_entry) = repo_entry {
                if vercmp(&repo_entry.version, &current_ver)
                    == Ordering::Greater
                {
                    out.debug(&format!(
                        "update > {} {} -> {} available",
                        pkg_name,
                        current_ver,
                        repo_entry.version
                    ));
                    let target = if installed_kind == Some("qbin") {
                        format!("bin@{}", pkg_name)
                    } else {
                        pkg_name.clone()
                    };
                    if !to_update.contains(&target) {
                        to_update.push(target);
                    }
                }
            }
        }
    }

    Ok(to_update)
}
