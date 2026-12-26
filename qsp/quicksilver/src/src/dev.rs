use std::{
    fs,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::{
    bail,
    Context,
    Result
};
use crate::{
    config::MainConfig,
    output::Output,
    pkg::{
        Manifest,
        Type
    }
};

fn ensure_dev_mode(cfg: &MainConfig) -> Result<()> {
    if !cfg.qs_dev_mode {
        bail!(
            "dev > developer mode is disabled (set 'qs_dev_mode = true' in [general] of qs.toml)"
        );
    }
    Ok(())
}

pub fn handle_dev_q(
    args: &[String],
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    ensure_dev_mode(cfg)?;
    let sub = args[0].trim();

    match sub {
        "@gensrc" => {
            let template = r#"name = "example"
version = "1.0.0"
description = "Package description"
level = 0
deps = []
build_deps = []

[source]
type = "source"
url = "https://example.com"
sha256 = ""
prepare = []
build = ["make -j$MAKE_JOBS"]
install = ["make install PREFIX=$PKG_DIR"]

# [use.flag_name]
# default = true
# deps = []
# enable_args = []
# disable_args = []
"#;
            fs::write("qs_build.toml", template)?;
            out.succ(
                "dev > generated qs_build.toml in current directory"
            );
            Ok(())
        }
        "@genbin" => {
            let template = r#"name = "example"
version = "1.0.0"
description = "Binary package description"
level = 0
deps = []
build_deps = []

[source]
type = "binary"
# url = "https://example.com"
# sha256 = ""
# install = []

# [use.flag_name]
# default = true
"#;
            fs::write("qs_bin.toml", template)?;
            out.succ(
                "dev > generated qs_bin.toml in current directory"
            );
            Ok(())
        }
        "@genmet" => {
            let template = r#"name = "example-meta"
version = "1.0.0"
description = "Meta package description"
level = 0
# Meta packages typically depend on other packages
deps = []
build_deps = []

[source]
type = "meta"
# prepare = []
# build = []
# install = []

# [use.flag_name]
# default = true
# deps = []
"#;
            fs::write("qs_meta.toml", template)?;
            out.succ(
                "dev > generated qs_meta.toml in current directory"
            );
            Ok(())
        }
        "@genfromsrc" => {
            let src_path = args
                .get(1)
                .map(PathBuf::from)
                .context(
                    "dev > missing path for -q@genfromsrc <PATH>"
                )?;
            let mut manifest = Manifest::load_manifest(&src_path)?;
            manifest.build_deps.clear();
            manifest.source = Type::Binary {
                url: None,
                sha256: None,
                install: Vec::new()
            };
            let toml_out = toml::to_string_pretty(&manifest)?;
            fs::write("qs_bin.toml", toml_out)?;
            out.succ(&format!(
                "dev > generated qs_bin.toml from {}",
                src_path.display()
            ));
            Ok(())
        }
        "@checkm" => {
            let m_path = args
                .get(1)
                .map(PathBuf::from)
                .context(
                    "dev > missing path for -q@checkm <PATH>"
                )?;
            let m = Manifest::load_manifest(&m_path)?;
            if m.name.trim().is_empty() || m.version.trim().is_empty() {
                bail!(
                    "dev > manifest '{}' has empty name or version",
                    m_path.display()
                );
            }
            if m.level > 2 {
                bail!(
                    "dev > invalid level {} in '{}' (allowed: 0, 1, 2)",
                    m.level,
                    m_path.display()
                );
            }
            out.succ(&format!(
                "dev > manifest '{}' ({} {}) is valid",
                m_path.display(),
                m.name,
                m.version
            ));
            Ok(())
        }
        "@dissha" => {
            let conf_path = Path::new(&cfg.qs_root_dir).join("qs.toml");
            let content = fs::read_to_string(&conf_path)
                .with_context(|| {
                    format!(
                        "dev > failed to read {}",
                        conf_path.display()
                    )
                })?;
            let mut val: toml::Value = toml::from_str(&content)
                .with_context(|| {
                    format!(
                        "dev > toml parse error in {}",
                        conf_path.display()
                    )
                })?;

            let build = val
                .get_mut("build")
                .and_then(|v| v.as_table_mut())
                .context("dev > no [build] section in qs.toml")?;
            build.insert(
                "check_sha256".to_string(),
                toml::Value::Boolean(false)
            );

            let out_str = toml::to_string_pretty(&val)
                .context("dev > failed to serialize qs.toml")?;
            fs::write(&conf_path, out_str)?;
            out.warn("dev > disabled check_sha256 in qs.toml");
            Ok(())
        }
        _ => bail!(
            "dev > unknown developer subcommand '{}'",
            sub
        )
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            continue;
        }
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(meta) = p.metadata() {
            total += meta.len();
        }
    }
    total
}

fn collect_installed_names(qs_root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for category in [
        "programs",
        "programs/libs",
        "programs/system"
    ] {
        let cat_dir = qs_root.join(category);
        let Ok(entries) = fs::read_dir(&cat_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .to_string_lossy()
                .to_string();
            if category == "programs"
                && (name == "libs" || name == "system")
            {
                continue;
            }
            if p.join("qs_current").exists() {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

pub fn dev_stats(
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    ensure_dev_mode(cfg)?;
    let qs_root = Path::new(&cfg.qs_root_dir);
    let installed = collect_installed_names(qs_root);

    let db_count = {
        let db_path = qs_root.join("db/amalgam.db.zst");
        if db_path.exists() {
            crate::repo::RepoIndex::load_from_zst(&db_path)
                .map(|idx| idx.packages.len())
                .unwrap_or(0)
        } else {
            0
        }
    };

    let bytes = dir_size(&qs_root.join("programs"));
    let mb = bytes as f64 / (1024.0 * 1024.0);

    out.info("dev > quicksilver statistics:");
    println!("  installed packages : {}", installed.len());
    println!("  available in db    : {}", db_count);
    println!("  programs disk size : {:.2} MiB", mb);
    Ok(())
}

pub fn dev_check_conf(
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    ensure_dev_mode(cfg)?;
    let conf_path = Path::new(&cfg.qs_root_dir).join("qs.toml");
    let raw = fs::read_to_string(&conf_path)
        .with_context(|| {
            format!(
                "dev > failed to read {}",
                conf_path.display()
            )
        })?;
    let _: toml::Value = toml::from_str(&raw)
        .with_context(|| {
            format!(
                "dev > syntax error in {}",
                conf_path.display()
            )
        })?;
    out.succ(&format!(
        "dev > {} syntax is valid",
        conf_path.display()
    ));
    Ok(())
}

pub fn dev_export_installed(
    cfg: &MainConfig,
    out: &Output
) -> Result<()> {
    ensure_dev_mode(cfg)?;
    let qs_root = Path::new(&cfg.qs_root_dir);
    let installed = collect_installed_names(qs_root);
    let export_path = qs_root.join("installed.txt");
    fs::write(
        &export_path,
        format!("{}\n", installed.join(" "))
    )?;
    out.succ(&format!(
        "dev > exported {} packages to {}",
        installed.len(),
        export_path.display()
    ));
    Ok(())
}
