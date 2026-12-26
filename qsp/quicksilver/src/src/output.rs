use crate::{
    argc::Cli,
    config::MainConfig,
    pkg::{
        Manifest,
        Type
    },
    vercmp::vercmp
};

use owo_colors::{
    OwoColorize,
    Style
};

use std::{
    cmp::Ordering,
    collections::HashMap,
    fs,
    path::Path
};

pub struct Output {
    color: bool,
    verbose: bool,
    log_adv: bool
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InAction {
    New,
    Rebuild,
    Upgrade,
    Downgrade,
    Delete,
    Interactive
}

pub struct StrEntry {
    pub manifest: Manifest,
    pub action: InAction,
    pub old_ver: Option<String>,
    pub repo: String,
    pub flags: HashMap<String, bool>
}

pub fn detect_action(
    qs_root: &Path,
    manifest: &Manifest
) -> (InAction, Option<String>) {
    let base = match manifest.level {
        0 => qs_root.join("programs"),
        1 => qs_root.join("programs/libs"),
        2 => qs_root.join("programs/system"),
        _ => qs_root.join("programs")
    }
    .join(&manifest.name);

    let current = base.join("qs_current");
    let Ok(target) = fs::read_link(&current) else {
        return (InAction::New, None);
    };

    let Some(oldv) = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
    else {
        return (InAction::New, None);
    };

    let action = match vercmp(&manifest.version, &oldv) {
        Ordering::Equal => InAction::Rebuild,
        Ordering::Greater => InAction::Upgrade,
        Ordering::Less => InAction::Downgrade
    };

    (action, Some(oldv))
}

pub fn print_str_entry(
    entry: &StrEntry
) {
    let m = &entry.manifest;

    let pkg = match m.source {
        Type::Source { .. } => "qsrc",
        Type::Binary { .. } => "qbin",
        Type::Meta { .. } => "qmet"
    };

    let action_badge = match entry.action {
        InAction::New => "n".green().bold().to_string(),
        InAction::Rebuild => "r".yellow().bold().to_string(),
        InAction::Upgrade => "u".cyan().bold().to_string(),
        InAction::Downgrade => "w".magenta().bold().to_string(),
        InAction::Delete => "d".red().bold().to_string(),
        InAction::Interactive => "i".blue().bold().to_string()
    };

    let ver_block = match (&entry.action, &entry.old_ver) {
        (InAction::Upgrade | InAction::Downgrade, Some(old)) => {
            format!(
                "[\"{}\" -> \"{}\"]",
                old.red(),
                m.version.green()
            )
        }
        _ => format!("[\"{}\"]", m.version.green())
    };

    let mut enabled: Vec<&String> = Vec::new();
    let mut disabled: Vec<&String> = Vec::new();

    for (k, &is_on) in &entry.flags {
        if is_on {
            enabled.push(k);
        } else {
            disabled.push(k);
        }
    }
    enabled.sort();
    disabled.sort();

    let mut flag_tokens: Vec<String> = Vec::new();
    for f in enabled {
        flag_tokens.push(f.green().to_string());
    }
    for f in disabled {
        flag_tokens.push(format!("-{}", f).red().to_string());
    }

    let flag_suffix = if flag_tokens.is_empty() {
        String::new()
    } else {
        format!(" ( {} )", flag_tokens.join(" "))
    };

    println!(
        "[ {} {} ] {}{}::{}{}",
        pkg.bold(),
        action_badge,
        m.name.bold(),
        ver_block,
        entry.repo,
        flag_suffix
    );
}

impl Output {
    pub fn from_cli(cli: &Cli) -> Self {
        Self {
            color: true,
            verbose: cli.verbose,
            log_adv: false
        }
    }

    pub fn from_cfg(&mut self, cfg: &MainConfig) {
        self.color = cfg.color;
        self.verbose = cfg.verbose;
        self.log_adv = cfg.qs_log_adv;
    }

    fn paint(
        &self,
        text: &str,
        style: Style
    ) -> String {
        if self.color {
            text.style(style).to_string()
        } else {
            text.to_string()
        }
    }

    pub fn info(&self, msg: &str) {
        if self.log_adv {
            let prefix = self.paint(
                "info ->",
                Style::new().blue().bold()
            );
            let text = self.paint(msg, Style::new().bold());
            println!(" {} {}", prefix, text);
        } else {
            let text = self.paint(msg, Style::new().bold());
            println!(" {}", text);
        }
    }

    pub fn succ(&self, msg: &str) {
        if self.log_adv {
            let prefix = self.paint(
                "succ ->",
                Style::new().green()
            );
            let text = self.paint(
                msg,
                Style::new().bold().underline()
            );
            println!(" {} {}", prefix, text);
        } else {
            let text = self.paint(msg, Style::new().bold());
            println!(" {}", text);
        }
    }

    pub fn warn(&self, msg: &str) {
        if self.log_adv {
            let prefix = self.paint(
                "warn ->",
                Style::new().bright_yellow().bold()
            );
            eprintln!(" {} {}", prefix, msg);
        } else {
            eprintln!(" {}", msg);
        }
    }

    pub fn err(&self, msg: &str) {
        if self.log_adv {
            let prefix = self.paint(
                "err! >>",
                Style::new().bright_red()
            );
            eprintln!(" {} {}", prefix, msg);
        } else {
            eprintln!(" {}", msg);
        }
    }

    pub fn debug(&self, msg: &str) {
        if self.verbose {
            if self.log_adv {
                let prefix = self.paint(
                    "verb ~>",
                    Style::new().bold()
                );
                let text = self.paint(msg, Style::new().bold());
                println!(" {} {}", prefix, text);
            } else {
                let text = self.paint(msg, Style::new().bold());
                println!(" {}", text);
            }
        }
    }
}
