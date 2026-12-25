//! Read the immutable Yog Script map in the native object, never the current
//! workspace's generated sidecars.
use std::{io, path::Path};

use object::{Object, ObjectSection};
use yog_ids::native_debug as ids;

use crate::SymbolError;

/// Reads the versioned JSON payload embedded in this exact native artifact.
/// An old or non-debug artifact does not carry a map.
///
/// # Errors
/// The native cannot be read, its object format is invalid, or the framed
/// section is malformed.
pub fn native_script_source_map(path: &Path) -> Result<Option<String>, SymbolError> {
    let binary = std::fs::read(path)?;
    let object = object::File::parse(&*binary)?;
    from_object(&object)
}

pub(super) fn from_object(object: &object::File<'_>) -> Result<Option<String>, SymbolError> {
    let Some(section) = object
        .section_by_name(ids::SOURCE_MAP_SECTION)
        .or_else(|| object.section_by_name(ids::SOURCE_MAP_MACH_SECTION))
    else {
        return Ok(None);
    };
    Ok(Some(payload(section.data()?)?))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid embedded Yog Script source map",
    )
}

fn payload(section: &[u8]) -> io::Result<String> {
    let body = section
        .strip_prefix(ids::SOURCE_MAP_MAGIC)
        .ok_or_else(invalid)?;
    let length = u32::from_le_bytes(
        body.get(..4)
            .ok_or_else(invalid)?
            .try_into()
            .map_err(|_| invalid())?,
    ) as usize;
    let bytes = body.get(4..).ok_or_else(invalid)?;
    let (text, padding) = bytes.split_at_checked(length).ok_or_else(invalid)?;
    if padding.iter().any(|byte| *byte != 0) {
        return Err(invalid());
    }
    String::from_utf8(text.to_vec()).map_err(|_| invalid())
}

#[cfg(test)]
mod tests;
