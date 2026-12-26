use std::{
    fs,
    path::{
        Path,
        PathBuf
    },
    process::Command
};
use crate::{
    config::MainConfig,
    musl::loader_name
};

pub struct IsolatedEnv {
    pub pkg_config_path: String,
    pub cpath: String,
    pub library_path: String,
    pub ld_library_path: String,
    pub cmake_prefix_path: String,
    pub path: String,
    pub python_path: String,
    pub aclocal_path: String,
    pub gi_typelib_path: String,
    pub xdg_data_dirs: String,
    pub perl5lib: String,
    pub cflags: String,
    pub cxxflags: String,
    pub fflags: String,
    pub fcflags: String,
    pub ldflags: String,
    pub rustflags: String,
    pub home: PathBuf,
    pub locale: String,
    pub tz: String
}

impl IsolatedEnv {
    pub fn apply(&self, cmd: &mut Command) {
        cmd
            .env("PKG_CONFIG_PATH", &self.pkg_config_path)
            .env("CPATH", &self.cpath)
            .env("LIBRARY_PATH", &self.library_path)
            .env("LD_LIBRARY_PATH", &self.ld_library_path)
            .env("CMAKE_PREFIX_PATH", &self.cmake_prefix_path)
            .env("PATH", &self.path)
            .env("PYTHONPATH", &self.python_path)
            .env("ACLOCAL_PATH", &self.aclocal_path)
            .env("GI_TYPELIB_PATH", &self.gi_typelib_path)
            .env("XDG_DATA_DIRS", &self.xdg_data_dirs)
            .env("PERL5LIB", &self.perl5lib)
            .env("CFLAGS", &self.cflags)
            .env("CXXFLAGS", &self.cxxflags)
            .env("FFLAGS", &self.fflags)
            .env("FCFLAGS", &self.fcflags)
            .env("LDFLAGS", &self.ldflags)
            .env("RUSTFLAGS", &self.rustflags)
            .env("HOME", &self.home)
            .env("XDG_CACHE_HOME", self.home.join(".cache"))
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env("XDG_STATE_HOME", self.home.join(".local/state"))
            .env("PYTHONNOUSERSITE", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
            .env("PIP_NO_INDEX", "1")
            .env("PIP_ROOT_USER_ACTION", "ignore")
            .env("CMAKE_FIND_USE_PACKAGE_REGISTRY", "FALSE")
            .env("CMAKE_FIND_PACKAGE_NO_PACKAGE_REGISTRY", "1")
            .env("LC_ALL", &self.locale)
            .env("LANG", &self.locale)
            .env("TZ", &self.tz);
    }
}

pub fn collect_isolated_env(
    qs_root: &Path,
    cfg: &MainConfig,
    sandbox_home: &Path
) -> IsolatedEnv {
    let mut pkg_configs = Vec::new();
    let mut cxx_includes = Vec::new();
    let mut includes = Vec::new();
    let mut libs = Vec::new();
    let mut prefixes = Vec::new();
    let mut bins = Vec::new();
    let mut py_paths = Vec::new();
    let mut aclocal_paths = Vec::new();
    let mut gi_paths = Vec::new();
    let mut xdg_dirs = Vec::new();
    let mut perl_paths = Vec::new();

    for category in ["programs/libs", "programs/system", "programs"] {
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

            prefixes.push(current.to_string_lossy().to_string());

            for pc in ["lib/pkgconfig", "lib64/pkgconfig", "share/pkgconfig"] {
                let p = current.join(pc);
                if p.is_dir() {
                    pkg_configs.push(p.to_string_lossy().to_string());
                }
            }

            let inc = current.join("include");
            if inc.is_dir() {
                let cxx_v1 = inc.join("c++/v1");
                if cxx_v1.is_dir() {
                    cxx_includes.push(cxx_v1.to_string_lossy().to_string());
                }
                includes.push(inc.to_string_lossy().to_string());
            }

            for bin_sub in ["bin", "sbin"] {
                let b = current.join(bin_sub);
                if b.is_dir() {
                    bins.push(b.to_string_lossy().to_string());
                }
            }

            let share = current.join("share");
            if share.is_dir() {
                xdg_dirs.push(share.to_string_lossy().to_string());

                let aclocal = share.join("aclocal");
                if aclocal.is_dir() {
                    aclocal_paths.push(aclocal.to_string_lossy().to_string());
                }

                let perl_share = share.join("perl5");
                if perl_share.is_dir() {
                    perl_paths.push(perl_share.to_string_lossy().to_string());
                }
            }

            for lib_sub in ["lib", "lib64"] {
                let l = current.join(lib_sub);
                if !l.is_dir() {
                    continue;
                }
                libs.push(l.to_string_lossy().to_string());

                let gi = l.join("girepository-1.0");
                if gi.is_dir() {
                    gi_paths.push(gi.to_string_lossy().to_string());
                }

                let perl_lib = l.join("perl5");
                if perl_lib.is_dir() {
                    perl_paths.push(perl_lib.to_string_lossy().to_string());
                }

                if let Ok(lib_entries) = fs::read_dir(&l) {
                    for le in lib_entries.flatten() {
                        let sub = le.path();
                        if !sub.is_dir() {
                            continue;
                        }
                        if le
                            .file_name()
                            .to_string_lossy()
                            .starts_with("python")
                        {
                            for pdn in ["site-packages", "dist-packages"] {
                                let sp = sub.join(pdn);
                                if sp.is_dir() {
                                    py_paths
                                        .push(sp.to_string_lossy().to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let is_sysroot = cfg.sysroot != "/";

    if is_sysroot && Path::new("/usr/include/c++/v1").is_dir() {
        cxx_includes.push("/usr/include/c++/v1".to_string());
    }

    let merge = |var: &str, mut extra: Vec<String>| -> String {
        if !is_sysroot || var == "PATH" {
            if let Ok(existing) = std::env::var(var) {
                if !existing.is_empty() {
                    extra.push(existing);
                }
            }
        }
        extra.join(":")
    };

    let inc_flags: String = includes
        .iter()
        .map(|i| format!("-isystem {}", i))
        .collect::<Vec<_>>()
        .join(" ");

    let cxx_inc_flags: String = cxx_includes
        .iter()
        .chain(includes.iter())
        .map(|i| format!("-isystem {}", i))
        .collect::<Vec<_>>()
        .join(" ");

    let l_flags: String = libs
        .iter()
        .map(|l| format!("-L{}", l))
        .collect::<Vec<_>>()
        .join(" ");

    let cpath = if is_sysroot {
        String::new()
    } else {
        std::env::var("CPATH").unwrap_or_default()
    };

    let library_path = merge("LIBRARY_PATH", libs.clone());
    let ld_library_path = if is_sysroot {
        std::env::var("LD_LIBRARY_PATH").unwrap_or_default()
    } else {
        merge("LD_LIBRARY_PATH", libs)
    };

    let b = &cfg.build;

    let append_flags = |base: &str, extra: &str| -> String {
        if base.is_empty() {
            extra.to_string()
        } else if extra.is_empty() {
            base.to_string()
        } else {
            format!("{} {}", base, extra)
        }
    };

    let full_cflags = append_flags(b.resolved_cflags(), &cxx_inc_flags);
    let full_cxxflags = append_flags(b.resolved_cxxflags(), &cxx_inc_flags);
    let base_ldflags = append_flags(&b.ldflags, &l_flags);

    let full_ldflags = if !b.use_ldflags_loader
        || cfg.sysroot != "/"
        || b.ldflags.contains("--dynamic-linker")
    {
        base_ldflags
    } else {
        format!(
            "{} -Wl,--dynamic-linker={}/programs/system/musl/qs_current/lib/{}",
            base_ldflags,
            cfg.qs_root_dir,
            loader_name()
        )
    };

    IsolatedEnv {
        pkg_config_path: merge("PKG_CONFIG_PATH", pkg_configs),
        cpath,
        library_path,
        ld_library_path,
        cmake_prefix_path: merge("CMAKE_PREFIX_PATH", prefixes),
        path: merge("PATH", bins),
        python_path: merge("PYTHONPATH", py_paths),
        aclocal_path: merge("ACLOCAL_PATH", aclocal_paths),
        gi_typelib_path: merge("GI_TYPELIB_PATH", gi_paths),
        xdg_data_dirs: merge("XDG_DATA_DIRS", xdg_dirs),
        perl5lib: merge("PERL5LIB", perl_paths),
        cflags: full_cflags,
        cxxflags: full_cxxflags,
        fflags: b.resolved_fflags().to_string(),
        fcflags: b.resolved_fcflags().to_string(),
        ldflags: full_ldflags,
        rustflags: b.rustflags.clone(),
        home: sandbox_home.to_path_buf(),
        locale: b.locale.clone(),
        tz: b.tz.clone()
    }
}
