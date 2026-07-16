use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HResult(pub i32);

impl HResult {
    #[must_use]
    pub const fn succeeded(self) -> bool {
        self.0 >= 0
    }

    pub fn ok(self, context: &'static str) -> Result<(), WindowsError> {
        if self.succeeded() {
            Ok(())
        } else {
            Err(WindowsError {
                hresult: self,
                context,
            })
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsError {
    pub hresult: HResult,
    pub context: &'static str,
}

impl Display for WindowsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} failed with HRESULT 0x{:08X}",
            self.context, self.hresult.0 as u32
        )
    }
}

impl Error for WindowsError {}

#[cfg(test)]
mod tests {
    use super::HResult;

    #[test]
    fn maps_success_and_failure() {
        assert!(HResult(0).ok("CoInitializeEx").is_ok());
        let error = HResult(-2)
            .ok("IUIAutomation::CreateTrueCondition")
            .unwrap_err();
        assert_eq!(error.hresult, HResult(-2));
        assert_eq!(error.context, "IUIAutomation::CreateTrueCondition");
    }
}
