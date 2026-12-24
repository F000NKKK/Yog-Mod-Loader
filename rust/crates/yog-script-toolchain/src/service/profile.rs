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
    pub(super) sdk: Option<yog_home::sdk::SdkSelection>,
}

impl RuntimeProfile {
    pub(super) fn locate() -> Result<Self, String> {
        let home = yog_home::Home::locate()?;
        let product =
            std::env::var(yog_home::profile::PRODUCT_ENV).unwrap_or_else(|_| "standalone".into());
        let sdk = crate::project::sdk::current()?;
        let release = match &sdk {
            Some(sdk) => format!("sdk-{}-cli-{}", sdk.version(), env!("CARGO_PKG_VERSION")),
            None => env!("CARGO_PKG_VERSION").to_owned(),
        };
        let mut profile = Self::at(home.root(), &product, &release).map_err(|e| e.to_string())?;
        profile.sdk = sdk;
        Ok(profile)
    }

    /// Existing default and SDK worker profiles owned by the current product
    /// and exact coordinator version. No project manifest is needed to stop
    /// a supervisor whose SDK or tools are being repaired.
    pub(super) fn all_current() -> Result<Vec<Self>, String> {
        let home = yog_home::Home::locate()?;
        let product =
            std::env::var(yog_home::profile::PRODUCT_ENV).unwrap_or_else(|_| "standalone".into());
        Self::all_at(home.root(), &product, env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())
    }

    fn all_at(home: &Path, product: &str, version: &str) -> io::Result<Vec<Self>> {
        if !valid_segment(product) || !valid_segment(version) {
            return Err(io::Error::other("invalid worker product or version"));
        }
        let workers = home.join("workers");
        let parent = workers.join(product);
        for dir in [&workers, &parent] {
            match fs::symlink_metadata(dir) {
                Ok(metadata) if metadata.is_dir() => {}
                Ok(_) => return Err(io::Error::other("worker profile parent is not a directory")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(error) => return Err(error),
            }
        }
        let suffix = format!("-cli-{version}");
        let mut profiles = Vec::new();
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let selected = name == version
                || name
                    .strip_prefix("sdk-")
                    .and_then(|name| name.strip_suffix(&suffix))
                    .is_some_and(|sdk| sdk.parse::<yog_home::sdk::SdkVersion>().is_ok());
            if selected {
                profiles.push(Self::at(home, product, name)?);
            }
        }
        Ok(profiles)
    }

    fn at(home: &Path, product: &str, version: &str) -> io::Result<Self> {
        if !valid_segment(product) || !valid_segment(version) {
            return Err(io::Error::other("invalid worker product or version"));
        }
        let parent = home.join("workers").join(product);
        fs::create_dir_all(&parent)?;
        let dir = parent.join(version);
        private_directory(&dir)?;
        Ok(Self {
            dir: dir.canonicalize()?,
            home: home.canonicalize()?,
            product: product.to_owned(),
            sdk: None,
        })
    }

    pub(super) fn lease(&self) -> io::Result<fs::File> {
        lock(&self.dir.join("supervisor.lock"))
    }

    /// Serializes competing CLI clients starting the same supervisor. It is
    /// separate from the Installer's per-product maintenance exclusion.
    pub(super) fn startup(&self) -> io::Result<fs::File> {
        lock(&self.dir.join("startup.lock"))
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
        lock(&dir.join("service.lock"))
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
        self.socket_directory()
            .map_err(|e| e.to_string())?
            .join(format!("{name}.sock"))
            .to_str()
            .map(str::to_owned)
            .ok_or("worker socket path is not UTF-8".into())
    }

    #[cfg(unix)]
    fn socket_directory(&self) -> io::Result<PathBuf> {
        use std::{
            collections::hash_map::DefaultHasher,
            hash::{Hash, Hasher},
        };
        // sockaddr_un.sun_path includes the terminating NUL.
        #[cfg(target_os = "macos")]
        const CAPACITY: usize = 104;
        #[cfg(not(target_os = "macos"))]
        const CAPACITY: usize = 108;
        let fits = |directory: &Path| {
            directory
                .join("yog-script-analyzer.sock")
                .as_os_str()
                .as_encoded_bytes()
                .len()
                < CAPACITY
        };
        if fits(&self.dir) {
            return Ok(self.dir.clone());
        }
        let mut hash = DefaultHasher::new();
        self.dir.hash(&mut hash);
        // SAFETY: geteuid has no arguments.
        let uid = unsafe { libc::geteuid() };
        // /tmp is the short system temp path on the supported Unix platforms.
        // Never follow a pre-existing directory link or use a shared directory.
        let fallback = Path::new("/tmp").join(format!("yog-{uid}-{:016x}", hash.finish()));
        private_directory(&fallback)?;
        if !fits(&fallback) {
            return Err(io::Error::other(
                "worker socket path exceeds the platform limit",
            ));
        }
        Ok(fallback)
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

fn private_directory(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    if let Err(e) = builder.create(dir)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    let metadata = fs::symlink_metadata(dir)?;
    if !metadata.is_dir() {
        return Err(io::Error::other("worker runtime path is not a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments.
        if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "worker runtime directory must be private",
            ));
        }
    }
    Ok(())
}

fn lock(path: &Path) -> io::Result<fs::File> {
    if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) {
        return Err(io::Error::other("worker lock is not a regular file"));
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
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
        let starting = stable.startup().unwrap();
        assert_eq!(
            stable.startup().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(nightly.startup().is_ok());
        assert!(stable.maintenance().is_ok());
        drop(starting);
        assert!(stable.startup().is_ok());
        let updating = stable.maintenance().unwrap();
        assert!(next.maintenance().is_err());
        assert!(nightly.maintenance().is_ok());
        drop(updating);
        assert!(next.maintenance().is_ok());
        assert!(RuntimeProfile::at(&home, "../other", "1.0").is_err());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn maintenance_enumerates_only_current_product_and_cli_sdk_profiles() {
        let home = std::env::temp_dir().join(format!(
            "yog-profile-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(
            RuntimeProfile::all_at(&home, "stable", "0.63.0")
                .unwrap()
                .is_empty()
        );
        for (product, version) in [
            ("stable", "0.63.0"),
            ("stable", "sdk-1.0.0-cli-0.63.0"),
            ("stable", "sdk-2.0.0-beta.1-cli-0.63.0"),
            ("stable", "sdk-1.0.0-cli-0.64.0"),
            ("stable", "0.64.0"),
            ("nightly", "sdk-1.0.0-cli-0.63.0"),
        ] {
            RuntimeProfile::at(&home, product, version).unwrap();
        }
        let mut found: Vec<_> = RuntimeProfile::all_at(&home, "stable", "0.63.0")
            .unwrap()
            .into_iter()
            .map(|profile| {
                profile
                    .dir
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                "0.63.0",
                "sdk-1.0.0-cli-0.63.0",
                "sdk-2.0.0-beta.1-cli-0.63.0"
            ]
        );
        assert!(RuntimeProfile::all_at(&home, "../nightly", "0.63.0").is_err());
        fs::remove_dir_all(home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn long_profile_paths_use_isolated_short_private_endpoints() {
        let home = std::env::temp_dir().join(format!(
            "yog-long-{}-{}",
            std::process::id(),
            "long".repeat(32)
        ));
        let stable = RuntimeProfile::at(&home, "stable", "1.0").unwrap();
        let nightly = RuntimeProfile::at(&home, "nightly", "1.0").unwrap();
        let first = stable.socket_directory().unwrap();
        let second = nightly.socket_directory().unwrap();
        assert_ne!(first, stable.dir);
        assert_ne!(first, second);
        assert_eq!(stable.socket_directory().unwrap(), first);
        assert!(stable.endpoint(Role::Analyzer).unwrap().len() < 104);
        assert!(nightly.endpoint(Role::Analyzer).unwrap().len() < 104);
        fs::remove_dir(first).unwrap();
        fs::remove_dir(second).unwrap();
        fs::remove_dir_all(home).unwrap();
    }
}
