//! Portable native identity and terminated UTF-16 admission.
use crate::PlatformError;
/// Which application identity a [`PlatformError::InvalidIdentity`] refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentityKind {
    /// The portable app id ([`validate_app_id`]).
    AppId,
    /// A Windows AppUserModelID ([`validate_aumid`]).
    Aumid,
}

impl std::fmt::Display for IdentityKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AppId => "app id",
            Self::Aumid => "AppUserModelID",
        })
    }
}

fn invalid(kind: IdentityKind, reason: &'static str) -> PlatformError {
    PlatformError::InvalidIdentity { kind, reason }
}

fn invalid_native_string(message: &str) -> PlatformError {
    PlatformError::WindowCreation {
        backend: "native-string",
        message: message.into(),
    }
}
/// Validate a Windows AppUserModelID on every host.
pub fn validate_aumid(id: &str) -> Result<(), PlatformError> {
    if id.is_empty()
        || id.encode_utf16().count() > 128
        || id.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        Err(invalid(
            IdentityKind::Aumid,
            "must be 1 to 128 UTF-16 units with no whitespace or control character",
        ))
    } else {
        Ok(())
    }
}
/// Validate an ASCII app identity: letters, digits, dot, dash and underscore.
/// It must also be one filesystem component and a valid AUMID.
pub fn validate_app_id(id: &str) -> Result<(), PlatformError> {
    validate_aumid(id).map_err(|_| {
        invalid(
            IdentityKind::AppId,
            "must be 1 to 128 characters with no whitespace or control character",
        )
    })?;
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        || id == "."
        || id == ".."
        || id.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || id.ends_with('.')
    {
        Err(invalid(
            IdentityKind::AppId,
            "must be one portable path component (letters, digits, `.`, `-`, `_`)",
        ))
    } else {
        Ok(())
    }
}
/// Encode a terminated Windows string, rejecting embedded terminators.
/// Workspace plumbing for the Windows backends (`__private::wide_null`).
pub(crate) fn wide_null(text: &str) -> Result<Vec<u16>, PlatformError> {
    wide_null_units(text.encode_utf16())
}
/// Encode already-wide path units, preserving unpaired surrogates.
pub(crate) fn wide_null_units(
    units: impl IntoIterator<Item = u16>,
) -> Result<Vec<u16>, PlatformError> {
    let mut out = Vec::new();
    for unit in units {
        if unit == 0 {
            return Err(invalid_native_string("native string contains NUL"));
        }
        out.push(unit);
    }
    out.push(0);
    Ok(out)
}
