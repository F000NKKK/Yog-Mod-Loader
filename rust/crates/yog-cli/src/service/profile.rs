//! Runtime addresses and the one-supervisor lease for each installation.
//! Different products and versions never share a socket, lock or log.
use crate::frontend::{Role, worker_name};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) struct RuntimeProfile {
    pub(super) dir: PathBuf,
    home: PathBuf,
    product: String,
}

impl RuntimeProfile {
    pub(super) fn locate() -> Result<Self, String> {
        let home = yog_home::Home::locate()?;
        let product =
            std::env::var(yog_home::profile::PRODUCT_ENV).unwrap_or_else(|_| "standalone".into());
        Self::at(home.root(), &product, env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())
    }

    fn at(home: &Path, product: &str, version: &str) -> io::Result<Self> {
        if !valid_segment(product) || !valid_segment(version) {
            return Err(io::Error::other("invalid worker product or version"));
        }
        let parent = home.join("workers").join(product);
        fs::create_dir_all(&parent)?;
        let dir = parent.join(version);
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        if let Err(e) = builder.create(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        let meta = fs::symlink_metadata(&dir)?;
        if !meta.is_dir() {
            return Err(io::Error::other("worker runtime path is not a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no arguments.
            if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "worker runtime directory must be private",
                ));
            }
        }
        Ok(Self {
            dir: dir.canonicalize()?,
            home: home.canonicalize()?,
            product: product.to_owned(),
        })
    }

    pub(super) fn lease(&self) -> io::Result<fs::File> {
        let path = self.dir.join("supervisor.lock");
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err(io::Error::other("worker lock is not a regular file"));
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock().map_err(io::Error::other)?;
        Ok(file)
    }

    /// The same kernel-owned lease is used by Installer across stop, file
    /// replacement, and receipt commit. It is per product (not per version).
    pub(super) fn maintenance(&self) -> io::Result<fs::File> {
        let dir = self.home.join("maintenance").join(&self.product);
        fs::create_dir_all(&dir)?;
        let metadata = fs::symlink_metadata(&dir)?;
        if !metadata.is_dir() {
            return Err(io::Error::other("maintenance path is not a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no arguments.
            if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o022 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "maintenance directory is not owned by current user",
                ));
            }
        }
        let path = dir.join("service.lock");
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err(io::Error::other("maintenance lock is not a regular file"));
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock().map_err(io::Error::other)?;
        Ok(file)
    }

    pub(super) fn endpoint(&self, role: Role) -> Result<String, String> {
        self.address(worker_name(role))
    }

    pub(super) fn analyzer_health(&self) -> Result<String, String> {
        self.address("analyzer-health")
    }

    pub(super) fn control(&self) -> Result<String, String> {
        self.address("supervisor")
    }

    #[cfg(unix)]
    fn address(&self, name: &str) -> Result<String, String> {
        self.dir
            .join(format!("{name}.sock"))
            .to_str()
            .map(str::to_owned)
            .ok_or("worker socket path is not UTF-8".into())
    }

    #[cfg(windows)]
    fn address(&self, name: &str) -> Result<String, String> {
        use std::{
            collections::hash_map::DefaultHasher,
            hash::{Hash, Hasher},
        };
        let mut hash = DefaultHasher::new();
        self.dir.hash(&mut hash);
        Ok(format!(r"\\.\pipe\yog-{:016x}-{name}", hash.finish()))
    }
}

fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
}

/// Only the holder of the profile lease may call this, and only for an
/// endpoint that has no live listener. Never remove an arbitrary path.
#[cfg(unix)]
pub(super) async fn clean_stale(endpoint: &str) -> io::Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let path = Path::new(endpoint);
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    // SAFETY: geteuid has no arguments.
    if !meta.file_type().is_socket() || meta.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "not an owned worker socket",
        ));
    }
    match yog_worker_channel::connect(endpoint).await {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "another worker still owns the endpoint",
        )),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
            ) =>
        {
            let current = fs::symlink_metadata(path)?;
            if current.ino() != meta.ino() || current.dev() != meta.dev() {
                return Err(io::Error::other("worker socket changed during cleanup"));
            }
            fs::remove_file(path)
        }
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
pub(super) async fn clean_stale(_endpoint: &str) -> io::Result<()> {
    // Named pipes have no stale filesystem path. The first instance flag and
    // its same-user ACL enforce exclusive ownership.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_and_version_have_disjoint_endpoints_and_locks() {
        let home = std::env::temp_dir().join(format!(
            "yog-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let stable = RuntimeProfile::at(&home, "stable", "1.0").unwrap();
        let nightly = RuntimeProfile::at(&home, "nightly", "1.0").unwrap();
        let next = RuntimeProfile::at(&home, "stable", "2.0").unwrap();
        assert_ne!(
            stable.endpoint(Role::Generator).unwrap(),
            nightly.endpoint(Role::Generator).unwrap()
        );
        assert_ne!(
            stable.endpoint(Role::Generator).unwrap(),
            next.endpoint(Role::Generator).unwrap()
        );
        assert_ne!(
            stable.endpoint(Role::Generator).unwrap(),
            stable.endpoint(Role::Compiler).unwrap()
        );
        let guard = stable.lease().unwrap();
        assert!(stable.lease().is_err());
        assert!(nightly.lease().is_ok());
        drop(guard);
        assert!(stable.lease().is_ok());
        let updating = stable.maintenance().unwrap();
        assert!(next.maintenance().is_err());
        assert!(nightly.maintenance().is_ok());
        drop(updating);
        assert!(next.maintenance().is_ok());
        assert!(RuntimeProfile::at(&home, "../other", "1.0").is_err());
        fs::remove_dir_all(home).unwrap();
    }
}
