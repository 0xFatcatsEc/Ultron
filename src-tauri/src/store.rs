use std::{fs, path::Path};

use serde::{de::DeserializeOwned, Serialize};

use crate::shell::ShellError;

pub const MAX_STORED_JSON_BYTES: u64 = 4 * 1024 * 1024;

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ShellError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(ShellError::new(
                "storage-unreadable",
                format!("Ultron could not read its local data: {error}"),
            ));
        }
    };
    if metadata.len() > MAX_STORED_JSON_BYTES {
        return Err(ShellError::new(
            "storage-too-large",
            "Ultron's local data file is larger than 4 MB.",
        ));
    }
    let bytes = fs::read(path).map_err(|error| {
        ShellError::new(
            "storage-unreadable",
            format!("Ultron could not read its local data: {error}"),
        )
    })?;
    let value = serde_json::from_slice(&bytes).map_err(|error| {
        ShellError::new(
            "storage-corrupt",
            format!("Ultron's local data file could not be parsed: {error}"),
        )
    })?;
    Ok(Some(value))
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), ShellError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ShellError::new(
                "storage-write",
                format!("Ultron could not create its data folder: {error}"),
            )
        })?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| {
        ShellError::new(
            "storage-write",
            format!("Ultron could not encode local data: {error}"),
        )
    })?;
    if bytes.len() as u64 > MAX_STORED_JSON_BYTES {
        return Err(ShellError::new(
            "storage-too-large",
            "Ultron's local data would be larger than 4 MB.",
        ));
    }
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temporary, &bytes).map_err(|error| {
        ShellError::new(
            "storage-write",
            format!("Ultron could not write its local data: {error}"),
        )
    })?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(ShellError::new(
            "storage-write",
            format!("Ultron could not replace its local data file: {error}"),
        ));
    }
    Ok(())
}
