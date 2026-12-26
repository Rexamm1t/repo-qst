use std::{
    collections::HashMap,
    fs,
    path::{
        Path,
        PathBuf
    }
};
use anyhow::{
    Context, bail
};
use crate::{
    config::MainConfig,
    pkg::{
        Manifest,
        Type
    },
    qsf::QsQsf
};

fn change_flags(
    state: &mut HashMap<String, bool>,
    flags: &[String]
) {
    for raw in flags {
        if let Some(name) = raw.strip_prefix("-") {
            state.insert(name.to_string(), false);
        } else {
            let name = raw.strip_prefix("+").unwrap_or(raw);
            state.insert(name.to_string(), true);
        }
    }
}

impl Manifest {
    pub fn get_source_info(&self) -> Option<(Option<&str>, Option<&str>)> {
        match &self.source {
            Type::Source { url, sha256, .. } => Some((url.as_deref(), sha256.as_deref())),
            Type::Binary { url, sha256, .. } => Some((url.as_deref(), sha256.as_deref())),
            Type::Meta { .. } => None
        }
    }

    pub fn load_manifest(qs_package_info: &Path) -> anyhow::Result<Self> {
        if qs_package_info.as_os_str().is_empty() {
            bail!("package manifest file is empty");
        }
        let qs_file = fs::read_to_string(qs_package_info)
            .with_context(|| format!(
                "failed to read manifest {:?}",
                qs_package_info
            ))?;
        let manifest: Self = toml::from_str(&qs_file)
            .with_context(|| format!(
                "failed to parse manifest (toml) {:?}",
                qs_package_info
            ))?;
        Ok(manifest)
    }

    pub fn install_dir(&self, qs_root: &Path) -> anyhow::Result<PathBuf> {
        let base = match self.level {
            0 => qs_root.join("programs"),
            1 => qs_root.join("programs/libs"),
            2 => qs_root.join("programs/system"),
            _ => anyhow::bail!("invalid package level {} in {}", self.level, self.name)
        };
        Ok(base.join(&self.name).join(&self.version))
    }

    pub fn resolve_flags(
        &self,
        cfg: &MainConfig,
        qsf: &QsQsf
    ) -> HashMap<String, bool> {
        let mut state = HashMap::new();

        for (flag, rule) in &self.use_flags {
            state.insert(flag.clone(), rule.default);
        }

        change_flags(&mut state, &cfg.use_flags);

        if let Some(in_qsf_flags) = qsf.packages.get(&self.name) {
            change_flags(&mut state, in_qsf_flags);
        }

        state
    }

    pub fn resolve_deps(
        &self,
        active_flags: &HashMap<String, bool>
    ) -> Vec<String> {
        let mut deps = self.deps.clone();

        for (flag, rule) in &self.use_flags {
            if active_flags.get(flag).copied().unwrap_or(false) {
                deps.extend(rule.deps.clone());
            }
        }

        deps
    }

    pub fn resolve_args(
        &self,
        active_flags: &HashMap<String, bool>
    ) -> Vec<String> {
        let mut args = Vec::new();

        for (flag, rule) in &self.use_flags {
            if active_flags.get(flag).copied().unwrap_or(false) {
                args.extend(rule.enable_args.clone());
            } else {
                args.extend(rule.disable_args.clone());
            }
        }

        args
    }
}
