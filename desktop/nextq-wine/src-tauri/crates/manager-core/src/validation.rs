use crate::ManagerError;
use std::path::Path;

pub(crate) fn validate_text(
    field: &str,
    value: &str,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<(), ManagerError> {
    let trimmed = value.trim();
    if (!allow_empty && trimmed.is_empty())
        || value.len() > max_bytes
        || value.chars().any(char::is_control)
    {
        return Err(ManagerError::InvalidInput(format!(
            "{field} must be {} and at most {max_bytes} bytes",
            if allow_empty { "valid" } else { "non-empty" }
        )));
    }
    Ok(())
}

pub(crate) fn validate_optional_text(
    field: &str,
    value: Option<&str>,
    max_bytes: usize,
) -> Result<(), ManagerError> {
    if let Some(value) = value {
        validate_text(field, value, max_bytes, true)?;
    }
    Ok(())
}

pub(crate) fn validate_relative_path(field: &str, value: &str) -> Result<(), ManagerError> {
    if value.is_empty()
        || value.len() > 4096
        || value.contains('\\')
        || value.contains(':')
        || value.chars().any(char::is_control)
        || Path::new(value).is_absolute()
        || value
            .split('/')
            .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return Err(ManagerError::InvalidInput(format!(
            "{field} must be a normalized relative path"
        )));
    }
    Ok(())
}

