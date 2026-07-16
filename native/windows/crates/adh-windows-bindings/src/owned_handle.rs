use std::ffi::c_void;
use std::ptr::NonNull;

use crate::sys;

struct OwnedResource<T, C: FnMut(T)> {
    value: Option<T>,
    close: C,
}

impl<T, C: FnMut(T)> OwnedResource<T, C> {
    fn new(value: T, close: C) -> Self {
        Self {
            value: Some(value),
            close,
        }
    }
}

impl<T, C: FnMut(T)> Drop for OwnedResource<T, C> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            (self.close)(value);
        }
    }
}

/// An owning non-null Win32 `HANDLE` closed exactly once on drop.
pub struct OwnedHandle(OwnedResource<NonNull<c_void>, fn(NonNull<c_void>)>);

// SAFETY: an owned Win32 HANDLE can be transferred between threads. The wrapper
// preserves single ownership and still closes the handle exactly once.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    /// Takes ownership of a valid, non-null, non-`INVALID_HANDLE_VALUE` handle.
    ///
    /// # Safety
    /// The caller must own the handle and must not close or transfer it after this call.
    pub unsafe fn from_raw(handle: *mut c_void) -> Option<Self> {
        let handle = NonNull::new(handle)?;
        if handle.as_ptr() as isize == -1 {
            return None;
        }
        Some(Self(OwnedResource::new(handle, sys::close_handle)))
    }

    #[must_use]
    pub fn as_raw(&self) -> *mut c_void {
        self.0.value.expect("owned handle is present").as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::OwnedResource;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn closes_resource_exactly_once() {
        let closes = Rc::new(Cell::new(0));
        let observed = Rc::clone(&closes);
        {
            let _resource = OwnedResource::new(42_u32, move |value| {
                assert_eq!(value, 42);
                observed.set(observed.get() + 1);
            });
        }
        assert_eq!(closes.get(), 1);
    }
}
