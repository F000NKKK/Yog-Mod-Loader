//! Clean generated project outputs under the compiler worker's project lease.
use std::{fs, io, path::Path};
use yog_ids::project;

pub(super) const WORDS: &[&str] = &["clean-generated"];

pub(super) fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: yog compile clean".into());
    }
    let root = yog_cli::project::manifest::project_root()?;
    clean(&root).map_err(|error| error.to_string())
}

fn directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "not a generated directory: {}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn clean(root: &Path) -> io::Result<()> {
    // Validate all roots before deleting anything. Never traverse a symlink.
    let obj = root.join(project::OBJ);
    let bin = root.join(project::BIN);
    let (obj_exists, bin_exists) = (directory(&obj)?, directory(&bin)?);
    if obj_exists {
        for entry in fs::read_dir(&obj)? {
            let entry = entry?;
            // Keep the locked inode; deleting it would let another worker
            // acquire a new lock while this job is still removing outputs.
            if entry.file_name() == "worker.lock" {
                continue;
            }
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        println!("cleaned {}", obj.display());
    }
    if bin_exists {
        fs::remove_dir_all(&bin)?;
        println!("removed {}", bin.display());
    }
    Ok(())
}
