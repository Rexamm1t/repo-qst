mod argc;
mod config;
mod output;
mod pkg;
mod pkg_prepare;
mod qsf;
mod fetch;
mod qsp;
mod lock;
mod manage;
mod repo;
mod dev;
mod vercmp;
mod isolated;
mod elfpatch;
mod musl;
mod libdb;

use anyhow::Result;
use argc::Cli;
use clap::Parser;
use config::MainConfig;
use libdb::LibIndex;
use output::Output;
use std::path::Path;

fn main() {
    let cli = Cli::parse();
    let mut out = Output::from_cli(&cli);

    if let Err(e) = run(&cli, &mut out) {
        out.err(&format!("{:#}", e));
        std::process::exit(1);
    }
}

fn run_install(
    targets: &[String],
    cfg: &MainConfig,
    qsf: &qsf::QsQsf,
    yes: bool,
    out: &Output
) -> Result<()> {
    let Some(plan) = qsp::qs_think(targets, cfg, qsf, yes, out)? else {
        out.warn("cli.install > installation aborted by user");
        return Ok(());
    };

    let qs_root = Path::new(&cfg.qs_root_dir);
    qsp::qs_fetch(&plan, cfg, out)?;

    let max_wave = plan
        .iter()
        .map(|item| item.wave)
        .max()
        .unwrap_or(0);

    for wave in 0..=max_wave {
        let wave_items: Vec<&qsp::InstallLoop> = plan
            .iter()
            .filter(|item| item.wave == wave)
            .collect();

        if wave_items.is_empty() {
            continue;
        }

        let mut to_build: Vec<&qsp::InstallLoop> = Vec::new();
        for item in wave_items.iter().copied() {
            if qsp::is_built_complete(item) {
                out.debug(&format!(
                    "install > {} {} already built, skipping",
                    item.entry.manifest.name,
                    item.entry.manifest.version
                ));
            } else {
                to_build.push(item);
            }
        }

        if !to_build.is_empty() {
            qsp::qs_alone(&to_build, cfg, out)?;
            let libdb = LibIndex::rebuild(qs_root, out)?;
            qsp::qs_out(&to_build, cfg, &libdb, out)?;
        }

        qsp::qs_nlink(&wave_items, cfg, out)?;
    }

    musl::refresh(qs_root, cfg, out)?;
    let _ = LibIndex::rebuild(qs_root, out)?;

    Ok(())
}

fn run(cli: &Cli, out: &mut Output) -> Result<()> {
    let cfg = MainConfig::load(cli, out)?;
    out.from_cfg(&cfg);

    let mut qsf = qsf::QsQsf::load(Path::new(&cfg.qs_root_dir), out)?;

    if cli.getdb {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        repo::sync_db(&cfg, out)?;
    }

    if let Some(ref queries) = cli.search {
        let _lock = lock::QsLock::acquire_shared(
            Path::new(&cfg.qs_root_dir)
        )?;
        repo::search_db(queries, &cfg, out)?;
    }

    if cli.update {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        let targets = repo::collect_updates(&cfg, out)?;
        if targets.is_empty() {
            out.succ("update > all installed packages are up to date");
        } else {
            run_install(&targets, &cfg, &qsf, cli.yes, out)?;
        }
    }

    if let Some(ref qsp_paths) = cli.install {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        run_install(qsp_paths, &cfg, &qsf, cli.yes, out)?;
    }

    if let Some(ref args) = cli.link {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        manage::switch_version(
            Path::new(&cfg.qs_root_dir),
            &args[0],
            &args[1],
            &cfg,
            out
        )?;
    }

    if let Some(ref targets) = cli.delete {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        for target in targets {
            manage::delete_pkg(
                Path::new(&cfg.qs_root_dir),
                target,
                &cfg,
                &qsf,
                cli.force,
                out
            )?;
        }
    }

    if cli.clean_up {
        let _lock = lock::QsLock::acquire_exclusive(
            Path::new(&cfg.qs_root_dir)
        )?;
        manage::clean_up(
            Path::new(&cfg.qs_root_dir),
            &cfg,
            out
        )?;
    }

    if let Some(ref pkg_args) = cli.package {
        let mut full_args = pkg_args.clone();
        full_args.extend(cli.extra_args.iter().cloned());
        manage::handle_package_cmd(
            &full_args,
            Path::new(&cfg.qs_root_dir),
            &mut qsf,
            out
        )?;
    }

    if let Some(ref dev_args) = cli.dev_cmd {
        let mut full_args = dev_args.clone();
        full_args.extend(cli.extra_args.iter().cloned());
        dev::handle_dev_q(&full_args, &cfg, out)?;
    }

    if cli.dev_stats {
        dev::dev_stats(&cfg, out)?;
    }

    if cli.dev_check_conf {
        dev::dev_check_conf(&cfg, out)?;
    }

    if cli.dev_export {
        dev::dev_export_installed(&cfg, out)?;
    }

    Ok(())
}
