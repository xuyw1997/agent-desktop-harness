use std::error::Error;
use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionIdentity {
    pub adh_version: String,
    pub runtime_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdentityError {
    VersionMismatch { expected: String, actual: String },
    RuntimeIdentityMismatch { expected: String, actual: String },
}

impl IdentityError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::VersionMismatch { .. } => "version_mismatch",
            Self::RuntimeIdentityMismatch { .. } => "runtime_identity_mismatch",
        }
    }
}

impl Display for IdentityError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::VersionMismatch { expected, actual } => {
                write!(
                    formatter,
                    "ADH version mismatch: expected {expected}, got {actual}"
                )
            }
            Self::RuntimeIdentityMismatch { expected, actual } => {
                write!(
                    formatter,
                    "runtime identity mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

impl Error for IdentityError {}

impl VersionIdentity {
    pub fn validate_peer(&self, peer: &Self) -> Result<(), IdentityError> {
        if self.adh_version != peer.adh_version {
            return Err(IdentityError::VersionMismatch {
                expected: self.adh_version.clone(),
                actual: peer.adh_version.clone(),
            });
        }
        if self.runtime_id != peer.runtime_id {
            return Err(IdentityError::RuntimeIdentityMismatch {
                expected: self.runtime_id.clone(),
                actual: peer.runtime_id.clone(),
            });
        }
        Ok(())
    }
}
