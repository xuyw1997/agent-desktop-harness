use std::io;

use crate::sys;

pub fn secure_random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut value = [0_u8; N];
    sys::fill_secure_random(&mut value)?;
    Ok(value)
}
