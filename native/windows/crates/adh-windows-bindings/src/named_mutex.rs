use std::fmt::{Display, Formatter};
use std::io;

use crate::{sys, OwnedHandle};

pub struct NamedMutex {
    _handle: OwnedHandle,
}

#[derive(Debug)]
pub enum NamedMutexError {
    AlreadyExists,
    Io(io::Error),
}

impl Display for NamedMutexError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyExists => formatter.write_str("named mutex already exists"),
            Self::Io(error) => Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for NamedMutexError {}

impl NamedMutex {
    pub fn acquire(name: &str) -> Result<Self, NamedMutexError> {
        let (handle, already_exists) =
            sys::create_named_mutex(name).map_err(NamedMutexError::Io)?;
        if already_exists {
            return Err(NamedMutexError::AlreadyExists);
        }
        Ok(Self { _handle: handle })
    }
}
