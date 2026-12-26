use std::{
    collections::HashMap,
    fs,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::{
    Context,
    Result
};
use goblin::elf::Elf;
use serde::{
    Deserialize,
    Serialize
};
use crate::output::Output;

#[derive(Serialize, Deserialize, Default)]
pub struct LibIndex {
    pub providers: HashMap<String, String>
}

impl LibIndex {
    pub fn load(db_path: &Path) -> Result<Self> {
        if !db_path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(db_path)
            .with_context(|| {
                format!("libdb > failed to read {}", db_path.display())
            })?;
        let index: Self = toml::from_str(&content)
            .with_context(|| {
                format!("libdb > parse error in {}", db_path.display())
            })?;
        Ok(index)
    }

    pub fn save(&self, db_path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self)
            .context("libdb > serialize error")?;
        fs::write(db_path, content)?;
        Ok(())
    }

    pub fn rebuild(
        qs_root: &Path,
        out: &Output
    ) -> Result<Self> {
        let mut providers = HashMap::new();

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
                    let lib_dir = current.join(sub);
                    if !lib_dir.is_dir() {
                        continue;
                    }
                    let path_str = lib_dir.to_string_lossy().to_string();
                    scan_lib_dir(&lib_dir, &path_str, &mut providers);
                }
            }
        }

        let index = Self { providers };
        let db_path = qs_root.join("lib_index.toml");
        index.save(&db_path)?;
        out.debug(&format!(
            "libdb > built {} entries",
            index.providers.len()
        ));
        Ok(index)
    }

    pub fn find(&self, soname: &str) -> Option<&str> {
        self.providers.get(soname).map(|s| s.as_str())
    }
}

fn scan_lib_dir(
    lib_dir: &Path,
    provider_path: &str,
    providers: &mut HashMap<String, String>
) {
    let Ok(entries) = fs::read_dir(lib_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.contains(".so") {
            continue;
        }
        let soname = read_soname(&path).unwrap_or(file_name);
        providers.insert(soname, provider_path.to_string());
    }
}

pub fn read_soname(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let elf = Elf::parse(&bytes).ok()?;
    elf.soname.map(|s| s.to_string())
}

pub fn read_needed(path: &Path) -> Result<Vec<String>> {
    let bytes = fs::read(path)?;
    let elf = Elf::parse(&bytes)?;
    Ok(elf.libraries.iter().map(|s| s.to_string()).collect())
}

pub fn is_dynamic(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let Ok(elf) = Elf::parse(&bytes) else {
        return false;
    };
    elf.dynamic.is_some()
}
