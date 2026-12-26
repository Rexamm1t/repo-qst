use std::{
    fmt::Write as _,
    fs,
    io::{
        self,
        Read
    },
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
use sha2::{
    Digest,
    Sha256
};
use crate::{
    config::MainConfig,
    output::Output
};

pub fn verify_sha256(
    cfg: &MainConfig,
    file_path: &Path,
    expected: &str
) -> Result<bool> {
    if !cfg.check_sha256 {
        return Ok(true);
    }

    let mut file = fs::File::open(file_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    let digest = hasher.finalize();
    let mut actual_hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(
            &mut actual_hex,
            "{:02x}",
            byte
        )?;
    }

    Ok(actual_hex.eq_ignore_ascii_case(expected.trim()))
}

fn distfiles_dir_for(
    distfiles_root: &Path,
    expected_sha256: Option<&str>
) -> Result<PathBuf> {
    let dir = match expected_sha256 {
        Some(hash) if hash.len() >= 2 => {
            let prefix = &hash[..2];
            distfiles_root.join(prefix)
        }
        _ => distfiles_root.to_path_buf()
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn fetch_distfile(
    url: &str,
    expected_sha256: Option<&str>,
    fallback_name: &str,
    cfg: &MainConfig,
    out: &Output
) -> Result<PathBuf> {
    let distfiles_root = Path::new(&cfg.qs_root_dir).join("distfiles");
    fs::create_dir_all(&distfiles_root)?;

    let clean_url = url.split('?').next().unwrap_or(url);
    let file_name = clean_url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);

    let distfiles_dir = distfiles_dir_for(
        &distfiles_root,
        expected_sha256
    )?;

    let dest_path = distfiles_dir.join(file_name);

    if dest_path.exists() {
        out.debug(&format!(
            "fetch > found cached {}",
            dest_path.display()
        ));
        if let Some(expected) = expected_sha256 {
            if verify_sha256(cfg, &dest_path, expected)? {
                out.succ(&format!(
                    "fetch > cached {} verified",
                    file_name
                ));
                return Ok(dest_path);
            }
            out.warn(&format!(
                "fetch > cached {} failed sha256, re-downloading qsp...",
                file_name
            ));
            let _ = fs::remove_file(&dest_path);
        } else {
            return Ok(dest_path);
        }
    }

    let part_path = distfiles_dir.join(format!(
        "{}.part",
        file_name
    ));
    out.info(&format!("fetch > downloading {}...", url));

    let responce = ureq::get(url)
        .call()
        .with_context(|| {
            format!("fetch > HTTP request failed for {}", url)
        })?;
    let mut reader = responce
        .into_body()
        .into_reader();
    let mut out_file = fs::File::create(&part_path)
        .with_context(|| {
            format!(
                "fetch > failed to create {}",
                part_path.display()
            )
        })?;
    io::copy(&mut reader, &mut out_file)
        .with_context(|| {
            format!(
                "fetch > failed to write stream to {}",
                dest_path.display()
            )
        })?;
    drop(out_file);

    fs::rename(&part_path, &dest_path)
        .with_context(|| {
            format!(
                "fetch > failed to finalize {}",
                dest_path.display()
            )
        })?;

    if let Some(expected) = expected_sha256 {
        if !verify_sha256(cfg, &dest_path, expected)? {
            let _ = fs::remove_file(&dest_path);
            bail!(
                "fetch > sha256 mismatch for {} (expected {})",
                file_name,
                expected
            );
        }
        out.succ(&format!(
            "fetch > {} sha256 ok :3",
            file_name
        ));
    }
    Ok(dest_path)
}
