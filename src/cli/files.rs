//! Reading and writing files. An existing file is never replaced.

use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
};

use rawshrink::{Result, raw::Raw};

pub fn load_bytes(path: &str) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}").into())
}

pub fn load(path: &str, prove: bool) -> Result<Raw> {
    read_named(path, &load_bytes(path)?, prove)
}

/// Read the sensor data; errors name the file
pub fn read_named(path: &str, data: &[u8], prove: bool) -> Result<Raw> {
    rawshrink::read(data, prove).map_err(|e| format!("{path}: {e}").into())
}

pub fn must_be_new(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(_) => Err(format!("{} already exists", path.display()).into()),
        Err(_) => Ok(()),
    }
}

/// Write next to the target first, so that no half file ever has its name
pub fn save(path: &Path, data: &[u8], like: &Path) -> Result<()> {
    must_be_new(path)?;
    let mut name = path.file_name().ok_or("no file name")?.to_os_string();
    name.push(".part");
    let part = path.with_file_name(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .map_err(|e| format!("{}: {e}", part.display()))?;
    let write = |file: &mut File| -> std::io::Result<()> {
        file.write_all(data)?;
        let source = std::fs::metadata(like)?;
        file.set_modified(source.modified()?)?;
        file.set_permissions(source.permissions())?;
        file.sync_all()
    };
    let mut done = write(&mut file);
    drop(file);
    if done.is_ok() {
        // Fails if the name has been taken in the meantime; not every file system has links
        done = match std::fs::hard_link(&part, path) {
            Ok(()) => std::fs::remove_file(&part),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            Err(_) => std::fs::rename(&part, path),
        };
    }
    done.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", path.display()).into()
    })
}

/// Read the input for a new file, with its name
pub fn load_for(input: &Path, output: &Path) -> Result<(Vec<u8>, String)> {
    must_be_new(output)?;
    let name = input.file_name().unwrap_or_default().to_string_lossy();
    Ok((std::fs::read(input)?, name.into()))
}
