use std::{
    path::Path,
    collections::HashMap,
    fs
};
use anyhow::{
    Context,
    Result
};

#[derive(Default)]
pub struct QsQsf {
    pub packages: HashMap<String, Vec<String>>,
}

impl QsQsf {    
    pub fn load(
        qs_root: &Path,
        out: &crate::output::Output
    ) -> Result<Self> {
        let qsf_path = qs_root.join("qsf.toml");
        if !qsf_path.exists() {
            out.warn(&format!(
                "qsf file {} is missing, creating empty template...",
                qsf_path.display()
            ));
            fs::write(&qsf_path, "# quicksilver flags file\n")
                .with_context(|| format!("failed to create {}", qsf_path.display()))?;
            return Ok(Self::default());
        }
        let qsf_file = fs::read_to_string(&qsf_path)
            .with_context(|| format!("could not be read {}", qsf_path.display()))?;
        let packages = toml::from_str(&qsf_file)
            .with_context(|| format!("toml err in {}", qsf_path.display()))?;

        Ok(Self{packages})
    }
    
    pub fn save(&self, qs_root: &Path) -> Result<()> {
        let qsf_path = qs_root.join("qsf.toml");
        let mut lines = vec!["# quicksilver flags file".to_string()];

        let mut keys: Vec<&String> = self.packages
            .keys()
            .collect();
        
        keys.sort();

        for pkg in keys {
            let flags = &self.packages[pkg];
            if flags.is_empty() {
                continue;
            }
            let quoted: Vec<String> = flags
                .iter()
                .map(|f| format!("\"{}\"", f))
                .collect();
            
            lines.push(format!("{} = [{}]", pkg, quoted.join(", ")));
        }

        lines.push(String::new());
        fs::write(&qsf_path, lines.join("\n"))
            .with_context(|| format!("failed to write {}", qsf_path.display()))?;
        Ok(())
    }
}
