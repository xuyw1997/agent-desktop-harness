use std::fmt;

use windows::core::BSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded,
    ExpandCollapseState_PartiallyExpanded, IUIAutomation, IUIAutomationCondition,
    IUIAutomationElement, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
    IUIAutomationValuePattern, ScrollAmount, ScrollAmount_LargeDecrement,
    ScrollAmount_LargeIncrement, ScrollAmount_NoAmount, TreeScope_Children,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_ScrollPatternId,
    UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
};

use crate::uia::{role_for, ComApartment};
use crate::{screen_rect_to_screenshot, NativeRect, PixelRect};

#[derive(Clone, Debug, PartialEq)]
pub struct UiActionTarget {
    pub element_index: u64,
    pub role: String,
    pub name: Option<String>,
    pub automation_id: Option<String>,
    pub class_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiActionKind {
    Invoke,
    AppendText { text: String, verify: bool },
    SetValue { value: String, verify: bool },
    Secondary { action: String, verify: bool },
    Scroll { dx: f64, dy: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiActionResult {
    pub applied: bool,
    pub relocated: bool,
    pub bounds: Option<PixelRect>,
    pub verified: bool,
    pub rejection_reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UiActionError {
    Stale,
    Ambiguous,
    Failed(String),
}

impl fmt::Display for UiActionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stale => formatter.write_str("element no longer matches the snapshot"),
            Self::Ambiguous => formatter.write_str("element relocation is ambiguous"),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for UiActionError {}

pub fn perform_uia_action(
    hwnd: isize,
    window_bounds: NativeRect,
    target: &UiActionTarget,
    action: &UiActionKind,
) -> Result<UiActionResult, UiActionError> {
    let _com = ComApartment::initialize().map_err(failed)?;
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| failed(error.to_string()))?
    };
    let root = unsafe {
        automation
            .ElementFromHandle(HWND(hwnd as *mut _))
            .map_err(|error| failed(error.to_string()))?
    };
    let condition = unsafe {
        automation
            .CreateTrueCondition()
            .map_err(|error| failed(error.to_string()))?
    };
    let mut candidates = Vec::new();
    let mut index = 0_u64;
    collect_matches(
        &root,
        &condition,
        target,
        window_bounds,
        &mut index,
        &mut candidates,
    )?;
    let (element, current_index, bounds, _) =
        select_candidate(candidates, target.element_index, target.name.as_deref())?;
    let relocated = current_index != target.element_index;
    let unsupported = |reason: &str| UiActionResult {
        applied: false,
        relocated,
        bounds,
        verified: false,
        rejection_reason: Some(reason.into()),
    };
    match action {
        UiActionKind::Invoke => {
            let Ok(pattern) = (unsafe {
                element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            }) else {
                if matches!(target.role.as_str(), "document" | "textbox" | "text_field") {
                    unsafe { element.SetFocus() }.map_err(|error| failed(error.to_string()))?;
                    return Ok(applied(relocated, bounds, true));
                }
                return Ok(unsupported("unsupported_pattern"));
            };
            unsafe { pattern.Invoke() }.map_err(|error| failed(error.to_string()))?;
            Ok(applied(relocated, bounds, true))
        }
        UiActionKind::AppendText { text, verify } => {
            let Ok(pattern) = (unsafe {
                element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            }) else {
                return Ok(unsupported("unsupported_pattern"));
            };
            let before = unsafe { pattern.CurrentValue() }
                .map(|value| value.to_string())
                .map_err(|error| failed(error.to_string()))?;
            let expected = format!("{before}{text}");
            unsafe { pattern.SetValue(&BSTR::from(expected.as_str())) }
                .map_err(|error| failed(error.to_string()))?;
            let verified = if *verify {
                unsafe { pattern.CurrentValue() }
                    .map(|value| normalized_text(&value.to_string()) == normalized_text(&expected))
                    .map_err(|error| failed(error.to_string()))?
            } else {
                true
            };
            if !verified {
                return Ok(UiActionResult {
                    applied: false,
                    relocated,
                    bounds,
                    verified: false,
                    rejection_reason: Some("verification_failed".into()),
                });
            }
            Ok(applied(relocated, bounds, true))
        }
        UiActionKind::SetValue { value, verify } => {
            let Ok(pattern) = (unsafe {
                element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            }) else {
                return Ok(unsupported("unsupported_pattern"));
            };
            let _ = unsafe { element.SetFocus() };
            unsafe { pattern.SetValue(&BSTR::from(value.as_str())) }
                .map_err(|error| failed(error.to_string()))?;
            let verified = if *verify {
                unsafe { pattern.CurrentValue() }
                    .map(|current| normalized_text(&current.to_string()) == normalized_text(value))
                    .map_err(|error| failed(error.to_string()))?
            } else {
                true
            };
            if !verified {
                return Ok(verification_failed(relocated, bounds));
            }
            Ok(applied(relocated, bounds, true))
        }
        UiActionKind::Secondary { action, verify } => {
            let verified = match action.as_str() {
                "invoke" => {
                    let Ok(pattern) = (unsafe {
                        element
                            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    }) else {
                        return Ok(unsupported("unsupported_pattern"));
                    };
                    unsafe { pattern.Invoke() }.map_err(|error| failed(error.to_string()))?;
                    true
                }
                "toggle" => {
                    let Ok(pattern) = (unsafe {
                        element
                            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    }) else {
                        return Ok(unsupported("unsupported_pattern"));
                    };
                    let before = unsafe { pattern.CurrentToggleState() }
                        .map_err(|error| failed(error.to_string()))?;
                    unsafe { pattern.Toggle() }.map_err(|error| failed(error.to_string()))?;
                    !*verify
                        || unsafe { pattern.CurrentToggleState() }
                            .map(|after| after != before)
                            .map_err(|error| failed(error.to_string()))?
                }
                "expand" | "collapse" => {
                    let Ok(pattern) = (unsafe {
                        element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                            UIA_ExpandCollapsePatternId,
                        )
                    }) else {
                        return Ok(unsupported("unsupported_pattern"));
                    };
                    if action == "expand" {
                        unsafe { pattern.Expand() }.map_err(|error| failed(error.to_string()))?;
                    } else {
                        unsafe { pattern.Collapse() }.map_err(|error| failed(error.to_string()))?;
                    }
                    !*verify
                        || unsafe { pattern.CurrentExpandCollapseState() }
                            .map(|state| {
                                if action == "expand" {
                                    state == ExpandCollapseState_Expanded
                                        || state == ExpandCollapseState_PartiallyExpanded
                                } else {
                                    state == ExpandCollapseState_Collapsed
                                }
                            })
                            .map_err(|error| failed(error.to_string()))?
                }
                "select" => {
                    let Ok(pattern) = (unsafe {
                        element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                            UIA_SelectionItemPatternId,
                        )
                    }) else {
                        return Ok(unsupported("unsupported_pattern"));
                    };
                    unsafe { pattern.Select() }.map_err(|error| failed(error.to_string()))?;
                    !*verify
                        || unsafe { pattern.CurrentIsSelected() }
                            .map(|selected| selected.as_bool())
                            .map_err(|error| failed(error.to_string()))?
                }
                _ => return Ok(unsupported("unsupported_action")),
            };
            if !verified {
                return Ok(verification_failed(relocated, bounds));
            }
            Ok(applied(relocated, bounds, true))
        }
        UiActionKind::Scroll { dx, dy } => {
            let Ok(pattern) = (unsafe {
                element.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            }) else {
                return Ok(unsupported("unsupported_pattern"));
            };
            unsafe { pattern.Scroll(scroll_amount(*dx), scroll_amount(*dy)) }
                .map_err(|error| failed(error.to_string()))?;
            Ok(applied(relocated, bounds, true))
        }
    }
}

type Candidate = (IUIAutomationElement, u64, Option<PixelRect>, Option<String>);

fn collect_matches(
    element: &IUIAutomationElement,
    condition: &IUIAutomationCondition,
    target: &UiActionTarget,
    window_bounds: NativeRect,
    next_index: &mut u64,
    candidates: &mut Vec<Candidate>,
) -> Result<(), UiActionError> {
    let current_index = *next_index;
    *next_index = next_index.saturating_add(1);
    let role = unsafe { element.CurrentControlType() }
        .map(role_for)
        .unwrap_or("unknown");
    let name = string_property(|| unsafe { element.CurrentName() });
    let automation_id = string_property(|| unsafe { element.CurrentAutomationId() });
    let class_name = string_property(|| unsafe { element.CurrentClassName() });
    if matches_target(
        target,
        role,
        name.as_deref(),
        automation_id.as_deref(),
        class_name.as_deref(),
    ) {
        let bounds = unsafe { element.CurrentBoundingRectangle() }
            .ok()
            .and_then(|rect| {
                let native = NativeRect {
                    left: rect.left,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                };
                (native.width() > 0 && native.height() > 0)
                    .then(|| screen_rect_to_screenshot(native, window_bounds))
            });
        candidates.push((element.clone(), current_index, bounds, name));
    }
    let children = unsafe { element.FindAll(TreeScope_Children, condition) }
        .map_err(|error| failed(error.to_string()))?;
    let length = unsafe { children.Length() }.map_err(|error| failed(error.to_string()))?;
    for child_index in 0..length {
        let child = unsafe { children.GetElement(child_index) }
            .map_err(|error| failed(error.to_string()))?;
        collect_matches(
            &child,
            condition,
            target,
            window_bounds,
            next_index,
            candidates,
        )?;
    }
    Ok(())
}

fn matches_target(
    target: &UiActionTarget,
    role: &str,
    name: Option<&str>,
    automation_id: Option<&str>,
    class_name: Option<&str>,
) -> bool {
    if role != target.role {
        return false;
    }
    if let Some(expected) = target.automation_id.as_deref() {
        return automation_id == Some(expected)
            && target
                .class_name
                .as_deref()
                .is_none_or(|value| class_name == Some(value));
    }
    name == target.name.as_deref()
        && target
            .class_name
            .as_deref()
            .is_none_or(|value| class_name == Some(value))
}

fn select_candidate_index<T>(
    candidates: &[(T, u64, Option<PixelRect>, Option<String>)],
    expected_index: u64,
    target_name: Option<&str>,
) -> Result<usize, UiActionError> {
    if let Some(position) = candidates
        .iter()
        .position(|(_, index, _, _)| *index == expected_index)
    {
        return Ok(position);
    }
    match candidates.len() {
        0 => Err(UiActionError::Stale),
        1 => Ok(0),
        _ => {
            if let Some(expected_name) = target_name {
                let mut matching = candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, _, _, name))| name.as_deref() == Some(expected_name))
                    .map(|(pos, _)| pos);
                if let (Some(first), None) = (matching.next(), matching.next()) {
                    return Ok(first);
                }
            }
            Err(UiActionError::Ambiguous)
        }
    }
}

fn select_candidate(
    mut candidates: Vec<Candidate>,
    expected_index: u64,
    target_name: Option<&str>,
) -> Result<Candidate, UiActionError> {
    let position = select_candidate_index(&candidates, expected_index, target_name)?;
    Ok(candidates.swap_remove(position))
}

fn string_property(read: impl FnOnce() -> windows::core::Result<BSTR>) -> Option<String> {
    read()
        .ok()
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty())
}

fn scroll_amount(value: f64) -> ScrollAmount {
    if value > 0.0 {
        ScrollAmount_LargeIncrement
    } else if value < 0.0 {
        ScrollAmount_LargeDecrement
    } else {
        ScrollAmount_NoAmount
    }
}

fn normalized_text(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn applied(relocated: bool, bounds: Option<PixelRect>, verified: bool) -> UiActionResult {
    UiActionResult {
        applied: true,
        relocated,
        bounds,
        verified,
        rejection_reason: None,
    }
}

fn verification_failed(relocated: bool, bounds: Option<PixelRect>) -> UiActionResult {
    UiActionResult {
        applied: false,
        relocated,
        bounds,
        verified: false,
        rejection_reason: Some("verification_failed".into()),
    }
}

fn failed(error: impl ToString) -> UiActionError {
    UiActionError::Failed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        matches_target, normalized_text, scroll_amount, select_candidate_index, UiActionError,
        UiActionTarget,
    };
    use windows::Win32::UI::Accessibility::{
        ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount,
    };

    #[test]
    fn relocation_prefers_automation_id_and_rejects_weak_mismatches() {
        let target = UiActionTarget {
            element_index: 4,
            role: "button".into(),
            name: Some("One".into()),
            automation_id: Some("num1Button".into()),
            class_name: Some("Button".into()),
        };
        assert!(matches_target(
            &target,
            "button",
            Some("1"),
            Some("num1Button"),
            Some("Button")
        ));
        assert!(!matches_target(
            &target,
            "button",
            Some("One"),
            Some("num2Button"),
            Some("Button")
        ));
    }

    #[test]
    fn scroll_signs_map_without_turning_zero_into_motion() {
        assert_eq!(scroll_amount(1.0), ScrollAmount_LargeIncrement);
        assert_eq!(scroll_amount(-1.0), ScrollAmount_LargeDecrement);
        assert_eq!(scroll_amount(0.0), ScrollAmount_NoAmount);
    }

    #[test]
    fn value_verification_accepts_windows_newline_normalization() {
        assert_eq!(normalized_text("one\r\ntwo\rthree"), "one\ntwo\nthree");
    }

    #[test]
    fn select_candidate_disambiguates_shared_automation_id_by_name() {
        let candidates = vec![
            ("width", 28_u64, None, Some("Width: Minimum1 Maximum99999".to_owned())),
            ("height", 33_u64, None, Some("Height: Minimum1 Maximum99999".to_owned())),
        ];
        assert_eq!(
            select_candidate_index(&candidates, 26, Some("Width: Minimum1 Maximum99999")),
            Ok(0)
        );
        assert_eq!(
            select_candidate_index(&candidates, 31, Some("Height: Minimum1 Maximum99999")),
            Ok(1)
        );
        assert!(matches!(
            select_candidate_index(&candidates, 26, Some("Other")),
            Err(UiActionError::Ambiguous)
        ));
    }
}
