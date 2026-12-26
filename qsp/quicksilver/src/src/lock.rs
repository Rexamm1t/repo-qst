use anyhow::{
    Context,
    Result
};
use std::{
    fs::{
        self,
        File,
        OpenOptions,
        TryLockError
    },
    io::{
        Read,
        Seek,
        SeekFrom,
        Write
    },
    path::Path
};

pub struct QsLock {
    _file: File
}

impl QsLock {
    pub fn acquire_exclusive(qs_root: &Path) -> Result<Self> {
        Self::acquire_inner(qs_root, true, false)
    }

    pub fn acquire_shared(qs_root: &Path) -> Result<Self> {
        Self::acquire_inner(qs_root, false, false)
    }

    pub fn acquire_exclusive_blocking(qs_root: &Path) -> Result<Self> {
        Self::acquire_inner(qs_root, true, true)
    }

    fn acquire_inner(
        qs_root: &Path,
        exclusive: bool,
        blocking: bool
    ) -> Result<Self> {
        fs::create_dir_all(qs_root)
            .with_context(|| {
                format!(
                    "lock > failed to create root dir {}",
                    qs_root.display()
                )
            })?;

        let lock_path = qs_root.join("qs.lock");

        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(&lock_path)
            .with_context(|| {
                format!(
                    "lock > failed to open {}",
                    lock_path.display()
                )
            })?;

        if blocking {
            if let Err(TryLockError::WouldBlock) = Self::try_lock_mode(
                &file,
                exclusive
            ) {
                let holder = Self::read_holder(&mut file);
                eprintln!(
                    "waiting for database lock ({}){}...",
                    lock_path.display(),
                    holder
                );
                Self::lock_blocking_mode(&file, exclusive)
                    .with_context(|| {
                        format!(
                            "lock > failed to acquire blocking lock on {}",
                            lock_path.display()
                        )
                    })?;
            }
        } else {
            Self::try_lock_mode(&file, exclusive)
                .map_err(|e| match e {
                    TryLockError::WouldBlock => {
                        let holder = Self::read_holder(&mut file);
                        anyhow::anyhow!(
                            "database is locked ({}): another instance of qs is running{}",
                            lock_path.display(),
                            holder
                        )
                    }
                    TryLockError::Error(io_err) => {
                        anyhow::anyhow!(
                            "lock > os error on {}: {}",
                            lock_path.display(),
                            io_err
                        )
                    }
                })?;
        }

        if exclusive {
            let _ = Self::write_holder(&mut file);
        }

        Ok(Self { _file: file })
    }

    fn try_lock_mode(
        file: &File,
        exclusive: bool
    ) -> std::result::Result<(), TryLockError> {
        if exclusive {
            file.try_lock()
        } else {
            file.try_lock_shared()
        }
    }

    fn lock_blocking_mode(
        file: &File,
        exclusive: bool
    ) -> std::io::Result<()> {
        if exclusive {
            file.lock()
        } else {
            file.lock_shared()
        }
    }

    fn write_holder(
        file: &mut File
    ) -> std::io::Result<()> {
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        writeln!(file, "pid={}", std::process::id())?;
        file.sync_data()?;
        Ok(())
    }

    fn read_holder(
        file: &mut File
    ) -> String {
        let mut content = String::new();
        if file.seek(SeekFrom::Start(0)).is_ok()
            && file.read_to_string(&mut content).is_ok()
        {
            let info = content.trim();
            if !info.is_empty() {
                return format!(" ({})", info);
            }
        }
        String::new()
    }
}
