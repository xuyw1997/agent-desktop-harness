use std::{fmt, io};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded,
    ExpandCollapseState_PartiallyExpanded, IUIAutomation, IUIAutomationElement,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTextPattern, IUIAutomationTogglePattern,
    IUIAutomationValuePattern, TreeScope_Subtree, UIA_AppBarControlTypeId,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId,
    UIA_CalendarControlTypeId, UIA_CheckBoxControlTypeId, UIA_ClassNamePropertyId,
    UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_CustomControlTypeId,
    UIA_DataGridControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_ExpandCollapsePatternId, UIA_GroupControlTypeId,
    UIA_HasKeyboardFocusPropertyId, UIA_HeaderControlTypeId, UIA_HeaderItemControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_InvokePatternId,
    UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId,
    UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_MenuBarControlTypeId,
    UIA_MenuControlTypeId, UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_PaneControlTypeId,
    UIA_ProgressBarControlTypeId, UIA_RadioButtonControlTypeId, UIA_ScrollBarControlTypeId,
    UIA_SelectionItemPatternId, UIA_SeparatorControlTypeId, UIA_SliderControlTypeId,
    UIA_SpinnerControlTypeId, UIA_SplitButtonControlTypeId, UIA_StatusBarControlTypeId,
    UIA_TabControlTypeId, UIA_TabItemControlTypeId, UIA_TableControlTypeId, UIA_TextControlTypeId,
    UIA_TextPatternId, UIA_ThumbControlTypeId, UIA_TitleBarControlTypeId, UIA_TogglePatternId,
    UIA_ToolBarControlTypeId, UIA_ToolTipControlTypeId, UIA_TreeControlTypeId,
    UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_WindowControlTypeId, UIA_CONTROLTYPE_ID,
};

use crate::{screen_rect_to_screenshot, NativeRect, PixelRect};

const MAX_NODES: usize = 10_000;
// Leave room for observation identity, artifact metadata, and JSON escaping
// inside the worker's 32 KiB emitted-result budget.
const MAX_COMPACT_TEXT_BYTES: usize = 48 * 1024;
const MAX_CAPTURE_ATTEMPTS: u32 = 3;
const MAX_PROVIDER_RETRIES: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UiCaptureFailure {
    pub attempt: u32,
    pub stage: String,
    pub message: String,
    pub hresult: Option<String>,
}

#[derive(Debug)]
pub struct UiTreeError {
    pub capture_attempts: u32,
    pub failures: Vec<UiCaptureFailure>,
}

impl UiTreeError {
    fn initialization(stage: &str, error: io::Error) -> Self {
        Self {
            capture_attempts: 0,
            failures: vec![capture_failure(0, stage, error)],
        }
    }
}

impl fmt::Display for UiTreeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = self
            .failures
            .last()
            .map(|failure| failure.message.as_str())
            .unwrap_or("UIA tree capture failed");
        write!(
            formatter,
            "UIA provider/cache capture failed after {} attempt(s): {message}",
            self.capture_attempts
        )
    }
}

impl std::error::Error for UiTreeError {}

#[derive(Debug)]
struct ProviderAttemptError {
    stage: &'static str,
    error: io::Error,
}

impl ProviderAttemptError {
    fn new(stage: &'static str, error: io::Error) -> Self {
        Self { stage, error }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UiSecondaryAction {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiElement {
    pub index: u64,
    pub parent_index: Option<u64>,
    pub depth: u32,
    pub role: String,
    pub name: Option<String>,
    pub value: Option<String>,
    pub automation_id: Option<String>,
    pub class_name: Option<String>,
    pub bounds: Option<PixelRect>,
    pub enabled: bool,
    pub visible: bool,
    pub keyboard_focusable: bool,
    pub focused: bool,
    pub actions: Vec<UiSecondaryAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiTree {
    pub compact_text: String,
    pub elements: Vec<UiElement>,
    pub raw_node_count: u64,
    pub text_truncated: bool,
    pub structure_stable: bool,
    pub capture_attempts: u32,
    pub capture_failures: Vec<UiCaptureFailure>,
}

pub fn read_control_tree(
    hwnd: isize,
    window_bounds: NativeRect,
    include_actions: bool,
) -> Result<UiTree, UiTreeError> {
    let _com = ComApartment::initialize()
        .map_err(|error| UiTreeError::initialization("initialize_com", error))?;
    // SAFETY: COM is initialized and the class/interface pairing is documented.
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .map_err(windows_error)
            .map_err(|error| UiTreeError::initialization("create_automation", error))?
    };
    // SAFETY: hwnd is a current window handle.
    let root = unsafe {
        automation
            .ElementFromHandle(HWND(hwnd as *mut _))
            .map_err(windows_error)
            .map_err(|error| UiTreeError::initialization("element_from_handle", error))?
    };
    // A true condition is the Raw View condition. Build the complete subtree and
    // all properties in one cache request so a returned tree never combines live
    // per-node property reads from different moments.
    let condition = unsafe { automation.CreateTrueCondition().map_err(windows_error) }
        .map_err(|error| UiTreeError::initialization("create_true_condition", error))?;
    let cache = unsafe { automation.CreateCacheRequest().map_err(windows_error) }
        .map_err(|error| UiTreeError::initialization("create_cache_request", error))?;
    let configure_cache = (|| -> io::Result<()> {
        unsafe {
            cache
                .SetTreeScope(TreeScope_Subtree)
                .map_err(windows_error)?;
            cache.SetTreeFilter(&condition).map_err(windows_error)?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_ClassNamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsKeyboardFocusablePropertyId,
                UIA_HasKeyboardFocusPropertyId,
            ] {
                cache.AddProperty(property).map_err(windows_error)?;
            }
            cache
                .AddPattern(UIA_ValuePatternId)
                .map_err(windows_error)?;
            cache.AddPattern(UIA_TextPatternId).map_err(windows_error)?;
            if include_actions {
                for pattern in [
                    UIA_InvokePatternId,
                    UIA_TogglePatternId,
                    UIA_ExpandCollapsePatternId,
                    UIA_SelectionItemPatternId,
                ] {
                    cache.AddPattern(pattern).map_err(windows_error)?;
                }
            }
        }
        Ok(())
    })();
    configure_cache
        .map_err(|error| UiTreeError::initialization("configure_cache_request", error))?;

    capture_stable_tree(|| {
        let cached_root = unsafe { root.BuildUpdatedCache(&cache).map_err(windows_error) }
            .map_err(|error| ProviderAttemptError::new("build_updated_cache", error))?;
        cached_tree(&cached_root, window_bounds, include_actions)
            .map_err(|error| ProviderAttemptError::new("walk_cached_tree", error))
    })
}

fn capture_stable_tree(
    mut capture: impl FnMut() -> Result<UiTree, ProviderAttemptError>,
) -> Result<UiTree, UiTreeError> {
    let mut previous_fingerprint = None;
    let mut latest = None;
    let mut capture_failures = Vec::new();
    let mut total_attempts = 0;
    let mut successful_attempts = 0;
    while successful_attempts < MAX_CAPTURE_ATTEMPTS
        && total_attempts < MAX_CAPTURE_ATTEMPTS + MAX_PROVIDER_RETRIES
    {
        total_attempts += 1;
        let mut tree = match capture() {
            Ok(tree) => tree,
            Err(error) => {
                capture_failures.push(capture_failure(total_attempts, error.stage, error.error));
                if capture_failures.len() as u32 > MAX_PROVIDER_RETRIES {
                    return Err(UiTreeError {
                        capture_attempts: total_attempts,
                        failures: capture_failures,
                    });
                }
                continue;
            }
        };
        successful_attempts += 1;
        let fingerprint = structural_fingerprint(&tree.elements);
        tree.capture_attempts = total_attempts;
        tree.capture_failures.clone_from(&capture_failures);
        tree.structure_stable = previous_fingerprint.as_ref() == Some(&fingerprint);
        if tree.structure_stable {
            return Ok(tree);
        }
        previous_fingerprint = Some(fingerprint);
        latest = Some(tree);
    }
    latest.ok_or(UiTreeError {
        capture_attempts: total_attempts,
        failures: capture_failures,
    })
}

fn capture_failure(attempt: u32, stage: &str, error: io::Error) -> UiCaptureFailure {
    let message = error.to_string();
    UiCaptureFailure {
        attempt,
        stage: stage.to_owned(),
        hresult: hresult_from_message(&message),
        message,
    }
}

fn hresult_from_message(message: &str) -> Option<String> {
    let start = message.rfind("0x")?;
    let value = message[start..]
        .chars()
        .take_while(|character| character.is_ascii_hexdigit() || *character == 'x')
        .collect::<String>();
    (value.len() == 10).then(|| value.to_ascii_lowercase())
}

struct WalkState {
    window_bounds: NativeRect,
    include_actions: bool,
    elements: Vec<UiElement>,
    raw_node_count: u64,
    compact_text: String,
    text_truncated: bool,
}

fn cached_tree(
    root: &IUIAutomationElement,
    window_bounds: NativeRect,
    include_actions: bool,
) -> io::Result<UiTree> {
    let mut state = WalkState {
        window_bounds,
        include_actions,
        elements: Vec::new(),
        raw_node_count: 0,
        compact_text: String::new(),
        text_truncated: false,
    };
    walk_cached(root, None, 0, &mut state)?;
    Ok(UiTree {
        compact_text: state.compact_text,
        elements: state.elements,
        raw_node_count: state.raw_node_count,
        text_truncated: state.text_truncated,
        structure_stable: false,
        capture_attempts: 0,
        capture_failures: Vec::new(),
    })
}

fn walk_cached(
    element: &IUIAutomationElement,
    parent_index: Option<u64>,
    depth: u32,
    state: &mut WalkState,
) -> io::Result<()> {
    state.raw_node_count += 1;
    if node_limit_reached(state.elements.len()) {
        state.text_truncated = true;
        return Ok(());
    }
    let index = state.elements.len() as u64;
    let role = property_or(element, |value| unsafe { value.CachedControlType() })
        .map(role_for)
        .unwrap_or("unknown")
        .to_owned();
    let name = bstr_property(element, |value| unsafe { value.CachedName() });
    let value_pattern = unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|pattern| pattern.CachedValue().ok())
            .map(|value| {
                value
                    .to_string()
                    .chars()
                    .take(16 * 1024)
                    .collect::<String>()
            })
            .filter(|value| !value.is_empty())
    };
    // Modern Notepad exposes its document body through TextPattern rather than
    // ValuePattern. Keep the same bounded public `value` projection for both so
    // fresh observations and `text_visible` verification can close the loop.
    let text_pattern = || unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .ok()
            .and_then(|pattern| pattern.DocumentRange().ok())
            .and_then(|range| range.GetText(16 * 1024).ok())
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty())
    };
    let value = value_pattern.or_else(text_pattern);
    let automation_id = bstr_property(element, |value| unsafe { value.CachedAutomationId() });
    let class_name = bstr_property(element, |value| unsafe { value.CachedClassName() });
    let bounds =
        property_or(element, |value| unsafe { value.CachedBoundingRectangle() }).and_then(|rect| {
            let native = NativeRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            (native.width() > 0 && native.height() > 0)
                .then(|| screen_rect_to_screenshot(native, state.window_bounds))
        });
    let enabled = property_or(element, |value| unsafe { value.CachedIsEnabled() })
        .is_some_and(|value| value.as_bool());
    let visible = !property_or(element, |value| unsafe { value.CachedIsOffscreen() })
        .is_some_and(|value| value.as_bool());
    let keyboard_focusable = property_or(element, |value| unsafe {
        value.CachedIsKeyboardFocusable()
    })
    .is_some_and(|value| value.as_bool());
    let focused = property_or(element, |value| unsafe { value.CachedHasKeyboardFocus() })
        .is_some_and(|value| value.as_bool());
    let actions = if state.include_actions {
        secondary_actions(element)
    } else {
        Vec::new()
    };
    let item = UiElement {
        index,
        parent_index,
        depth,
        role,
        name,
        value,
        automation_id,
        class_name,
        bounds,
        enabled,
        visible,
        keyboard_focusable,
        focused,
        actions,
    };
    append_compact(&item, state);
    state.elements.push(item);

    // Cached links and properties all belong to the same BuildUpdatedCache result.
    let children = match unsafe { element.GetCachedChildren() } {
        Ok(children) => children,
        // UIA represents a cached leaf as S_OK plus a null element array.
        // windows-rs rejects the null interface and surfaces HRESULT(0), so
        // treat that exact result as an empty child collection.
        Err(error) if error.code().0 == 0 => return Ok(()),
        Err(error) => return Err(windows_error(error)),
    };
    // SAFETY: children is a live element array.
    let length = unsafe { children.Length().map_err(windows_error)? };
    for child_index in 0..length {
        if node_limit_reached(state.elements.len()) {
            state.text_truncated = true;
            break;
        }
        // SAFETY: child_index is within the array length.
        let child = unsafe { children.GetElement(child_index).map_err(windows_error)? };
        walk_cached(&child, Some(index), depth.saturating_add(1), state)?;
    }
    Ok(())
}

fn secondary_actions(element: &IUIAutomationElement) -> Vec<UiSecondaryAction> {
    let mut actions = Vec::new();
    if unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .is_ok()
    } {
        actions.push(secondary_action("invoke", "Invoke"));
    }
    if unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .is_ok()
    } {
        actions.push(secondary_action("toggle", "Toggle"));
    }
    if let Ok(pattern) = unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
    } {
        match unsafe { pattern.CachedExpandCollapseState() } {
            Ok(value) if value == ExpandCollapseState_Collapsed => {
                actions.push(secondary_action("expand", "Expand"));
            }
            Ok(value)
                if value == ExpandCollapseState_Expanded
                    || value == ExpandCollapseState_PartiallyExpanded =>
            {
                actions.push(secondary_action("collapse", "Collapse"));
            }
            _ => {}
        }
    }
    if unsafe {
        element
            .GetCachedPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .is_ok()
    } {
        actions.push(secondary_action("select", "Select"));
    }
    actions
}

fn secondary_action(id: &str, label: &str) -> UiSecondaryAction {
    UiSecondaryAction {
        id: id.into(),
        label: label.into(),
    }
}

type StructuralFingerprint = Vec<(Option<u64>, String, Option<String>, Option<String>)>;

fn structural_fingerprint(elements: &[UiElement]) -> StructuralFingerprint {
    elements
        .iter()
        .map(|element| {
            (
                element.parent_index,
                element.role.clone(),
                element.automation_id.clone(),
                element.class_name.clone(),
            )
        })
        .collect()
}

fn append_compact(element: &UiElement, state: &mut WalkState) {
    append_compact_with_limit(
        element,
        &mut state.compact_text,
        &mut state.text_truncated,
        MAX_COMPACT_TEXT_BYTES,
    );
}

fn append_compact_with_limit(
    element: &UiElement,
    compact_text: &mut String,
    text_truncated: &mut bool,
    maximum_bytes: usize,
) {
    if *text_truncated {
        return;
    }
    let name = element.name.as_deref().unwrap_or("");
    let value = element.value.as_deref().unwrap_or("");
    let line = format!(
        "{}[{}] {} {} {}\n",
        "  ".repeat(element.depth as usize),
        element.index,
        element.role,
        name,
        value,
    );
    if compact_text.len() + line.len() > maximum_bytes {
        *text_truncated = true;
    } else {
        compact_text.push_str(&line);
    }
}

fn node_limit_reached(element_count: usize) -> bool {
    element_count >= MAX_NODES
}

fn property_or<T>(
    element: &IUIAutomationElement,
    read: impl FnOnce(&IUIAutomationElement) -> windows::core::Result<T>,
) -> Option<T> {
    read(element).ok()
}

fn bstr_property(
    element: &IUIAutomationElement,
    read: impl FnOnce(&IUIAutomationElement) -> windows::core::Result<windows::core::BSTR>,
) -> Option<String> {
    read(element)
        .ok()
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty())
}

pub(crate) fn role_for(control_type: UIA_CONTROLTYPE_ID) -> &'static str {
    match control_type {
        value if value == UIA_ButtonControlTypeId => "button",
        value if value == UIA_CalendarControlTypeId => "calendar",
        value if value == UIA_CheckBoxControlTypeId => "checkbox",
        value if value == UIA_ComboBoxControlTypeId => "combobox",
        value if value == UIA_DataGridControlTypeId => "grid",
        value if value == UIA_DataItemControlTypeId => "gridcell",
        value if value == UIA_DocumentControlTypeId => "document",
        value if value == UIA_EditControlTypeId => "textbox",
        value if value == UIA_GroupControlTypeId => "group",
        value if value == UIA_HeaderControlTypeId => "header",
        value if value == UIA_HeaderItemControlTypeId => "headeritem",
        value if value == UIA_HyperlinkControlTypeId => "link",
        value if value == UIA_ImageControlTypeId => "image",
        value if value == UIA_ListControlTypeId => "list",
        value if value == UIA_ListItemControlTypeId => "listitem",
        value if value == UIA_MenuBarControlTypeId => "menubar",
        value if value == UIA_MenuControlTypeId => "menu",
        value if value == UIA_MenuItemControlTypeId => "menuitem",
        value if value == UIA_PaneControlTypeId => "pane",
        value if value == UIA_ProgressBarControlTypeId => "progressbar",
        value if value == UIA_RadioButtonControlTypeId => "radio",
        value if value == UIA_ScrollBarControlTypeId => "scrollbar",
        value if value == UIA_SeparatorControlTypeId => "separator",
        value if value == UIA_SliderControlTypeId => "slider",
        value if value == UIA_SpinnerControlTypeId => "spinner",
        value if value == UIA_SplitButtonControlTypeId => "splitbutton",
        value if value == UIA_StatusBarControlTypeId => "statusbar",
        value if value == UIA_TabControlTypeId => "tablist",
        value if value == UIA_TabItemControlTypeId => "tab",
        value if value == UIA_TableControlTypeId => "table",
        value if value == UIA_TextControlTypeId => "text",
        value if value == UIA_ThumbControlTypeId => "thumb",
        value if value == UIA_TitleBarControlTypeId => "titlebar",
        value if value == UIA_ToolBarControlTypeId => "toolbar",
        value if value == UIA_ToolTipControlTypeId => "tooltip",
        value if value == UIA_TreeControlTypeId => "tree",
        value if value == UIA_TreeItemControlTypeId => "treeitem",
        value if value == UIA_WindowControlTypeId => "window",
        value if value == UIA_AppBarControlTypeId => "appbar",
        value if value == UIA_CustomControlTypeId => "custom",
        _ => "unknown",
    }
}

pub(crate) struct ComApartment {
    uninitialize: bool,
}

impl ComApartment {
    pub(crate) fn initialize() -> io::Result<Self> {
        // SAFETY: null reserved pointer is required by CoInitializeEx.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self { uninitialize: true })
        } else if result.0 == 0x8001_0106u32 as i32 {
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(io::Error::other(format!(
                "COM initialization failed: 0x{:08x}",
                result.0 as u32
            )))
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: paired with a successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn windows_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;

    use windows::Win32::UI::Accessibility::{
        UIA_ButtonControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
        UIA_ScrollBarControlTypeId,
    };

    use super::{
        append_compact_with_limit, capture_stable_tree, hresult_from_message, node_limit_reached,
        read_control_tree, role_for, structural_fingerprint, ProviderAttemptError, UiElement,
        UiTree, MAX_NODES,
    };
    use crate::NativeRect;

    #[test]
    fn common_notepad_control_types_are_normalized() {
        assert_eq!(role_for(UIA_DocumentControlTypeId), "document");
        assert_eq!(role_for(UIA_EditControlTypeId), "textbox");
        assert_eq!(role_for(UIA_ButtonControlTypeId), "button");
        assert_eq!(role_for(UIA_ScrollBarControlTypeId), "scrollbar");
    }

    #[test]
    fn structural_fingerprint_ignores_live_text_but_detects_scrollbar_topology() {
        let mut root = UiElement {
            index: 0,
            parent_index: None,
            depth: 0,
            role: "window".into(),
            name: Some("Track A".into()),
            value: Some("00:01".into()),
            automation_id: None,
            class_name: Some("QQMusic".into()),
            bounds: None,
            enabled: true,
            visible: true,
            keyboard_focusable: false,
            focused: false,
            actions: Vec::new(),
        };
        let before = structural_fingerprint(&[root.clone()]);
        root.name = Some("Track B".into());
        root.value = Some("00:02".into());
        assert_eq!(before, structural_fingerprint(&[root.clone()]));

        let scrollbar = UiElement {
            index: 1,
            parent_index: Some(0),
            depth: 1,
            role: "scrollbar".into(),
            name: None,
            value: None,
            automation_id: None,
            class_name: Some("ScrollBar".into()),
            bounds: None,
            enabled: true,
            visible: true,
            keyboard_focusable: false,
            focused: false,
            actions: Vec::new(),
        };
        assert_ne!(before, structural_fingerprint(&[root, scrollbar]));
    }

    #[test]
    fn empty_child_tree_still_normalizes_its_root() {
        let root = UiElement {
            index: 0,
            parent_index: None,
            depth: 0,
            role: "window".into(),
            name: Some("Empty".into()),
            value: None,
            automation_id: None,
            class_name: None,
            bounds: None,
            enabled: true,
            visible: true,
            keyboard_focusable: false,
            focused: false,
            actions: Vec::new(),
        };
        let mut text = String::new();
        let mut truncated = false;
        append_compact_with_limit(&root, &mut text, &mut truncated, 1024);
        assert_eq!(text, "[0] window Empty \n");
        assert!(!truncated);
    }

    #[test]
    fn huge_trees_and_compact_text_have_hard_limits() {
        assert!(!node_limit_reached(MAX_NODES - 1));
        assert!(node_limit_reached(MAX_NODES));
        let element = UiElement {
            index: 0,
            parent_index: None,
            depth: 0,
            role: "text".into(),
            name: Some("too long".into()),
            value: None,
            automation_id: None,
            class_name: None,
            bounds: None,
            enabled: true,
            visible: true,
            keyboard_focusable: false,
            focused: false,
            actions: Vec::new(),
        };
        let mut text = String::new();
        let mut truncated = false;
        append_compact_with_limit(&element, &mut text, &mut truncated, 4);
        assert!(text.is_empty());
        assert!(truncated);
    }

    #[test]
    fn invalid_hwnd_is_reported_as_a_com_uia_failure() {
        assert!(read_control_tree(
            0,
            NativeRect {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            },
            false,
        )
        .is_err());
    }

    fn test_tree(name: &str) -> UiTree {
        UiTree {
            compact_text: format!("[0] window {name}\n"),
            elements: vec![UiElement {
                index: 0,
                parent_index: None,
                depth: 0,
                role: "window".into(),
                name: Some(name.into()),
                value: None,
                automation_id: None,
                class_name: None,
                bounds: None,
                enabled: true,
                visible: true,
                keyboard_focusable: false,
                focused: false,
                actions: Vec::new(),
            }],
            raw_node_count: 1,
            text_truncated: false,
            structure_stable: false,
            capture_attempts: 0,
            capture_failures: Vec::new(),
        }
    }

    fn chromium_shaped_tree(node_count: usize) -> UiTree {
        let elements = (0..node_count)
            .map(|index| UiElement {
                index: index as u64,
                parent_index: (index > 0).then(|| ((index - 1) / 8) as u64),
                depth: if index == 0 { 0 } else { 1 },
                role: if index == 0 { "window" } else { "pane" }.into(),
                name: Some(format!("Chromium node {index}")),
                value: None,
                automation_id: Some(format!("node-{index}")),
                class_name: Some("Chrome_RenderWidgetHostHWND".into()),
                bounds: None,
                enabled: true,
                visible: true,
                keyboard_focusable: false,
                focused: false,
                actions: Vec::new(),
            })
            .collect::<Vec<_>>();
        UiTree {
            compact_text: "[0] window Chromium\n".into(),
            raw_node_count: elements.len() as u64,
            elements,
            text_truncated: true,
            structure_stable: false,
            capture_attempts: 0,
            capture_failures: Vec::new(),
        }
    }

    #[test]
    fn large_chromium_shaped_tree_stabilizes_without_unbounded_capture() {
        let tree = chromium_shaped_tree(5_000);
        let mut captures = VecDeque::from([Ok(tree.clone()), Ok(tree)]);

        let observed = capture_stable_tree(|| captures.pop_front().expect("capture result"))
            .expect("large stable tree should succeed");

        assert!(observed.structure_stable);
        assert_eq!(observed.capture_attempts, 2);
        assert_eq!(observed.elements.len(), 5_000);
        assert!(captures.is_empty());
    }

    #[test]
    fn provider_cache_failure_is_retried_once_and_retained_on_success() {
        let mut results = VecDeque::from([
            Err(ProviderAttemptError::new(
                "walk_cached_tree",
                io::Error::other("Malformed Cacheresponse pTreeStructure String (0x80004005)"),
            )),
            Ok(test_tree("Stable")),
            Ok(test_tree("Stable")),
        ]);

        let tree = capture_stable_tree(|| results.pop_front().expect("capture result"))
            .expect("retry should recover");

        assert!(tree.structure_stable);
        assert_eq!(tree.capture_attempts, 3);
        assert_eq!(tree.capture_failures.len(), 1);
        assert_eq!(tree.capture_failures[0].attempt, 1);
        assert_eq!(
            tree.capture_failures[0].hresult.as_deref(),
            Some("0x80004005")
        );
    }

    #[test]
    fn second_provider_cache_failure_returns_structured_attempt_history() {
        let mut results = VecDeque::from([
            Err(ProviderAttemptError::new(
                "build_updated_cache",
                io::Error::other("first provider failure (0x80004005)"),
            )),
            Err(ProviderAttemptError::new(
                "walk_cached_tree",
                io::Error::other("second provider failure (0x80004005)"),
            )),
        ]);

        let error = capture_stable_tree(|| results.pop_front().expect("capture result"))
            .expect_err("only one provider retry is allowed");

        assert_eq!(error.capture_attempts, 2);
        assert_eq!(error.failures.len(), 2);
        assert_eq!(error.failures[1].stage, "walk_cached_tree");
        assert_eq!(hresult_from_message("no HRESULT"), None);
    }
}
