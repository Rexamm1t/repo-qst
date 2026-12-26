use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "qs",
    version,
    about = "Advenced and modern package manager developed for Amalgam Linux"
)]
pub struct Cli {
    #[arg(short = 'i', long = "install", num_args = 1.., value_names = ["QSP_PATH"], global = true)]
    pub install: Option<Vec<String>>,

    #[arg(short='l', long = "link", num_args = 2, value_names = ["PKG", "VERSION"], global = true)]
    pub link: Option<Vec<String>>,

    #[arg(short = 'g', long = "getdb", global = true)]
    pub getdb: bool,

    #[arg(short = 's', long = "search", num_args = 1.., value_names = ["QUERY"], global = true)]
    pub search: Option<Vec<String>>,

    #[arg(short = 'u', long = "update", global = true)]
    pub update: bool,

    #[arg(short = 'F', long = "force", global = true)]
    pub force: bool,

    #[arg(short = 'p', long = "package", num_args = 1.., value_names = ["SUBCMD"], global = true)]
    pub package: Option<Vec<String>>,

    #[arg(trailing_var_arg = true, hide = true)]
    pub extra_args: Vec<String>,

    #[arg(short = 'q', num_args = 1.., value_names = ["DEV_CMD"], global = true)]
    pub dev_cmd: Option<Vec<String>>,

    #[arg(short = 'f', global = true)]
    pub dev_stats: bool,

    #[arg(short = 'w', global = true)]
    pub dev_check_conf: bool,

    #[arg(short = 'o', global = true)]
    pub dev_export: bool,

    #[arg(short = 'd', long = "delete", num_args = 1.., value_names = ["TARGET"], global = true)]
    pub delete: Option<Vec<String>>,

    #[arg(short = 'z', long = "clean-up", global = true)]
    pub clean_up: bool,

    #[arg(short = 'y', long = "yes", global = true)]
    pub yes: bool,

    #[arg(short = 'C', long = "other-conf", global = true)]
    pub other_conf: Option<PathBuf>,

    #[arg(short = 'R', long = "other-root", global = true)]
    pub qs_root_dir: Option<String>,

    #[arg(short = 't', long = "sysroot", global = true)]
    pub sysroot: Option<String>,

    #[arg(short = 'j', long, global = true)]
    pub make_jobs: Option<usize>,

    #[arg(short = 'v', long, global = true)]
    pub verbose: bool,
}
