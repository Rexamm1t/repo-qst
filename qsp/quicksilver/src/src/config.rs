use crate::{
    argc::Cli,
    output::Output
};
use anyhow::{
    Context,
    Result
};
use serde::{
    Deserialize,
    Serialize
};
use std::{
    fs,
    io,
    path::Path
};

const QS_CFG_PATH: &str = "/amalgam/qs/qs.toml";

fn check_qs(
    out: &Output,
    qs_custom_dir: Option<&Path>,
    qs_custom_cfg: Option<&Path>
) -> Result<()> {
    let qs_dir = if let Some(dir) = qs_custom_dir
        .filter(|p| !p.as_os_str().is_empty())
    {
        dir
    } else {
        Path::new("/amalgam/qs")
    };

    let qs_cfg = if let Some(cfg) = qs_custom_cfg
        .filter(|p| !p.as_os_str().is_empty())
    {
        cfg
    } else {
        Path::new(QS_CFG_PATH)
    };
    let qsm_path = qs_dir.join("qsm");

    if qs_dir.exists() {
        if !qs_dir.is_dir() {
            let msg = format!(
                "config > currently, {:?} is file: create dir or use other path",
                qs_dir
            );
            return Err(
                io::Error::new(io::ErrorKind::AlreadyExists, msg).into()
            );
        }
    } else {
        out.info(&format!("config > creating {:?} dir...", qs_dir));
        fs::create_dir_all(qs_dir)?;
    }

    if !qs_cfg.exists() {
        out.warn(&format!(
            "config > configuration file {:?} is missing, creating new...",
            qs_cfg
        ));
        let default = ConfigFile::from(&MainConfig::default());
        let toml_str = toml::to_string_pretty(&default)
            .context("failed to serialize default config")?;
        fs::write(qs_cfg, toml_str)?;
    }

    if !qsm_path.exists() {
        let default_mirrors = "\
# Amalgam Linux / quicksilver mirror list
#Mirrors are tried from top to bottom

https://raw.githubusercontent.com/Rexamm1t/repo-qst/main/
";
        fs::write(&qsm_path, default_mirrors)?;
    }

    Ok(())
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct ConfigFile {
    pub general: Option<GeneralSection>,
    pub output: Option<OutputSection>,
    pub build: Option<BuildSection>
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct GeneralSection {
    pub qs_root_dir: Option<String>,
    pub qs_dev_mode: Option<bool>,
    pub sysroot: Option<String>
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct OutputSection {
    pub color: Option<bool>,
    pub verbose: Option<bool>,
    pub qs_log_adv: Option<bool>
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct BuildSection {
    pub in_ram: Option<bool>,
    pub make_jobs: Option<usize>,
    pub use_flags: Option<Vec<String>>,
    pub check_sha256: Option<bool>,
    pub common_flags: Option<String>,
    pub cflags: Option<String>,
    pub cxxflags: Option<String>,
    pub fflags: Option<String>,
    pub fcflags: Option<String>,
    pub ldflags: Option<String>,
    pub rustflags: Option<String>,
    #[serde(alias = "use_patchelf")]
    pub use_rpath_fix: Option<bool>,
    pub use_ldflags_loader: Option<bool>,
    pub use_musl_path: Option<bool>,
    pub use_loader_symlink: Option<bool>,
    pub musl_path_dir: Option<String>,
    pub loader_symlink_dir: Option<String>,
    pub locale: Option<String>,
    pub tz: Option<String>,
    pub target_arch: Option<String>
}

#[derive(Debug, Clone)]
pub struct BuildConfig {
    pub common_flags: String,
    pub cflags: String,
    pub cxxflags: String,
    pub fflags: String,
    pub fcflags: String,
    pub ldflags: String,
    pub rustflags: String,
    pub use_rpath_fix: bool,
    pub use_ldflags_loader: bool,
    pub use_musl_path: bool,
    pub use_loader_symlink: bool,
    pub musl_path_dir: String,
    pub loader_symlink_dir: String,
    pub locale: String,
    pub tz: String,
    pub target_arch: String
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            common_flags: "-O2 -pipe".to_string(),
            cflags: String::new(),
            cxxflags: String::new(),
            fflags: String::new(),
            fcflags: String::new(),
            ldflags: "-Wl,--as-needed".to_string(),
            rustflags: String::new(),
            use_rpath_fix: true,
            use_ldflags_loader: true,
            use_musl_path: true,
            use_loader_symlink: true,
            musl_path_dir: String::new(),
            loader_symlink_dir: String::new(),
            locale: "C".to_string(),
            tz: "UTC".to_string(),
            target_arch: String::new()
        }
    }
}

impl BuildConfig {
    pub fn resolved_cflags(&self) -> &str {
        if self.cflags.is_empty() {
            &self.common_flags
        } else {
            &self.cflags
        }
    }
    pub fn resolved_cxxflags(&self) -> &str {
        if self.cxxflags.is_empty() {
            &self.common_flags
        } else {
            &self.cxxflags
        }
    }
    pub fn resolved_fflags(&self) -> &str {
        if self.fflags.is_empty() {
            &self.common_flags
        } else {
            &self.fflags
        }
    }
    pub fn resolved_fcflags(&self) -> &str {
        if self.fcflags.is_empty() {
            &self.common_flags
        } else {
            &self.fcflags
        }
    }
}

#[derive(Debug)]
pub struct MainConfig {
    pub qs_root_dir: String,
    pub qs_dev_mode: bool,
    pub sysroot: String,
    pub color: bool,
    pub verbose: bool,
    pub qs_log_adv: bool,
    pub in_ram: bool,
    pub make_jobs: usize,
    pub use_flags: Vec<String>,
    pub check_sha256: bool,
    pub build: BuildConfig
}

impl Default for MainConfig {
    fn default() -> Self {
        Self {
            qs_root_dir: "/amalgam/qs".to_string(),
            qs_dev_mode: false,
            sysroot: "/".to_string(),
            color: true,
            verbose: false,
            qs_log_adv: false,
            in_ram: false,
            make_jobs: num_cpus::get_physical(),
            use_flags: Vec::new(),
            check_sha256: true,
            build: BuildConfig::default()
        }
    }
}

impl From<&MainConfig> for ConfigFile {
    fn from(cfg: &MainConfig) -> Self {
        Self {
            general: Some(GeneralSection {
                qs_root_dir: Some(cfg.qs_root_dir.clone()),
                qs_dev_mode: Some(cfg.qs_dev_mode),
                sysroot: Some(cfg.sysroot.clone())
            }),
            output: Some(OutputSection {
                color: Some(cfg.color),
                verbose: Some(cfg.verbose),
                qs_log_adv: Some(cfg.qs_log_adv)
            }),
            build: Some(BuildSection {
                in_ram: Some(cfg.in_ram),
                make_jobs: Some(cfg.make_jobs),
                use_flags: Some(cfg.use_flags.clone()),
                check_sha256: Some(cfg.check_sha256),
                common_flags: Some(cfg.build.common_flags.clone()),
                cflags: Some(cfg.build.cflags.clone()),
                cxxflags: Some(cfg.build.cxxflags.clone()),
                fflags: Some(cfg.build.fflags.clone()),
                fcflags: Some(cfg.build.fcflags.clone()),
                ldflags: Some(cfg.build.ldflags.clone()),
                rustflags: Some(cfg.build.rustflags.clone()),
                use_rpath_fix: Some(cfg.build.use_rpath_fix),
                use_ldflags_loader: Some(cfg.build.use_ldflags_loader),
                use_musl_path: Some(cfg.build.use_musl_path),
                use_loader_symlink: Some(cfg.build.use_loader_symlink),
                musl_path_dir: Some(cfg.build.musl_path_dir.clone()),
                loader_symlink_dir: Some(cfg.build.loader_symlink_dir.clone()),
                locale: Some(cfg.build.locale.clone()),
                tz: Some(cfg.build.tz.clone()),
                target_arch: Some(cfg.build.target_arch.clone())
            })
        }
    }
}

impl MainConfig {
    pub fn load(
        cli: &Cli,
        out: &Output
    ) -> Result<Self> {
        check_qs(
            out,
            cli.qs_root_dir.as_deref().map(Path::new),
            cli.other_conf.as_deref()
        )
        .context("config > init error")?;

        let mut cfg = Self::default();

        let cfg_path = cli
            .other_conf
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(QS_CFG_PATH));

        if cfg_path.exists() {
            let content = fs::read_to_string(cfg_path)
                .with_context(|| {
                    format!("config > could not read {}", cfg_path.display())
                })?;

            let file_cfg: ConfigFile = toml::from_str(&content)
                .with_context(|| {
                    format!("config > toml error in {}", cfg_path.display())
                })?;

            if let Some(general) = file_cfg.general {
                if let Some(dir) = general.qs_root_dir {
                    cfg.qs_root_dir = dir;
                }
                if let Some(dev) = general.qs_dev_mode {
                    cfg.qs_dev_mode = dev;
                }
                if let Some(v) = general.sysroot {
                    cfg.sysroot = v;
                }
            }

            if let Some(out) = file_cfg.output {
                if let Some(color) = out.color {
                    cfg.color = color;
                }
                if let Some(verbose) = out.verbose {
                    cfg.verbose = verbose;
                }
                if let Some(log_adv) = out.qs_log_adv {
                    cfg.qs_log_adv = log_adv;
                }
            }

            if let Some(build) = file_cfg.build {
                if let Some(inram) = build.in_ram {
                    cfg.in_ram = inram;
                }
                if let Some(jobs) = build.make_jobs {
                    cfg.make_jobs = jobs;
                }
                if let Some(flags) = build.use_flags {
                    cfg.use_flags = flags;
                }
                if let Some(e_cha256) = build.check_sha256 {
                    cfg.check_sha256 = e_cha256;
                }
                if let Some(v) = build.common_flags {
                    cfg.build.common_flags = v;
                }
                if let Some(v) = build.cflags {
                    cfg.build.cflags = v;
                }
                if let Some(v) = build.cxxflags {
                    cfg.build.cxxflags = v;
                }
                if let Some(v) = build.fflags {
                    cfg.build.fflags = v;
                }
                if let Some(v) = build.fcflags {
                    cfg.build.fcflags = v;
                }
                if let Some(v) = build.ldflags {
                    cfg.build.ldflags = v;
                }
                if let Some(v) = build.rustflags {
                    cfg.build.rustflags = v;
                }
                if let Some(v) = build.use_rpath_fix {
                    cfg.build.use_rpath_fix = v;
                }
                if let Some(v) = build.use_ldflags_loader {
                    cfg.build.use_ldflags_loader = v;
                }
                if let Some(v) = build.use_musl_path {
                    cfg.build.use_musl_path = v;
                }
                if let Some(v) = build.use_loader_symlink {
                    cfg.build.use_loader_symlink = v;
                }
                if let Some(v) = build.musl_path_dir {
                    cfg.build.musl_path_dir = v;
                }
                if let Some(v) = build.loader_symlink_dir {
                    cfg.build.loader_symlink_dir = v;
                }
                if let Some(v) = build.locale {
                    cfg.build.locale = v;
                }
                if let Some(v) = build.tz {
                    cfg.build.tz = v;
                }
                if let Some(v) = build.target_arch {
                    cfg.build.target_arch = v;
                }
            }
        }

        if let Some(ref dir) = cli.qs_root_dir {
            if !dir.is_empty() {
                cfg.qs_root_dir = dir.clone();
            }
        }
        if let Some(ref s) = cli.sysroot {
            if !s.is_empty() {
                cfg.sysroot = s.clone();
            }
        }
        if cli.verbose {
            cfg.verbose = true;
        }
        if let Some(jobs) = cli.make_jobs {
            cfg.make_jobs = jobs;
        }

        Ok(cfg)
    }
}
