use std::io;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationValuePattern, TreeScope_Children, UIA_AppBarControlTypeId,
    UIA_ButtonControlTypeId, UIA_CalendarControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId, UIA_CustomControlTypeId, UIA_DataGridControlTypeId,
    UIA_DataItemControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_GroupControlTypeId, UIA_HeaderControlTypeId, UIA_HeaderItemControlTypeId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuBarControlTypeId, UIA_MenuControlTypeId,
    UIA_MenuItemControlTypeId, UIA_PaneControlTypeId, UIA_ProgressBarControlTypeId,
    UIA_RadioButtonControlTypeId, UIA_ScrollBarControlTypeId, UIA_SeparatorControlTypeId,
    UIA_SliderControlTypeId, UIA_SpinnerControlTypeId, UIA_SplitButtonControlTypeId,
    UIA_StatusBarControlTypeId, UIA_TabControlTypeId, UIA_TabItemControlTypeId,
    UIA_TableControlTypeId, UIA_TextControlTypeId, UIA_ThumbControlTypeId,
    UIA_TitleBarControlTypeId, UIA_ToolBarControlTypeId, UIA_ToolTipControlTypeId,
    UIA_TreeControlTypeId, UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_WindowControlTypeId,
    UIA_CONTROLTYPE_ID,
};

use crate::{screen_rect_to_screenshot, NativeRect, PixelRect};

const MAX_NODES: usize = 10_000;
const MAX_COMPACT_TEXT_BYTES: usize = 64 * 1024;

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
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiTree {
    pub compact_text: String,
    pub elements: Vec<UiElement>,
    pub raw_node_count: u64,
    pub text_truncated: bool,
}

pub fn read_control_tree(hwnd: isize, window_bounds: NativeRect) -> io::Result<UiTree> {
    let _com = ComApartment::initialize()?;
    // SAFETY: COM is initialized and the class/interface pairing is documented.
    let automation: IUIAutomation = unsafe {
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(windows_error)?
    };
    // SAFETY: hwnd is a current window handle.
    let root = unsafe {
        automation
            .ElementFromHandle(HWND(hwnd as *mut _))
            .map_err(windows_error)?
    };
    // SAFETY: automation is a live COM object.
    let condition = unsafe { automation.CreateTrueCondition().map_err(windows_error)? };
    let mut state = WalkState {
        condition: &condition,
        window_bounds,
        elements: Vec::new(),
        raw_node_count: 0,
        compact_text: String::new(),
        text_truncated: false,
    };
    walk(&root, None, 0, &mut state)?;
    Ok(UiTree {
        compact_text: state.compact_text,
        elements: state.elements,
        raw_node_count: state.raw_node_count,
        text_truncated: state.text_truncated,
    })
}

struct WalkState<'a> {
    condition: &'a IUIAutomationCondition,
    window_bounds: NativeRect,
    elements: Vec<UiElement>,
    raw_node_count: u64,
    compact_text: String,
    text_truncated: bool,
}

fn walk(
    element: &IUIAutomationElement,
    parent_index: Option<u64>,
    depth: u32,
    state: &mut WalkState<'_>,
) -> io::Result<()> {
    state.raw_node_count += 1;
    if node_limit_reached(state.elements.len()) {
        state.text_truncated = true;
        return Ok(());
    }
    let index = state.elements.len() as u64;
    let role = property_or(element, |value| unsafe { value.CurrentControlType() })
        .map(role_for)
        .unwrap_or("unknown")
        .to_owned();
    let name = bstr_property(element, |value| unsafe { value.CurrentName() });
    let value = unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .and_then(|pattern| pattern.CurrentValue().ok())
            .map(|value| {
                value
                    .to_string()
                    .chars()
                    .take(16 * 1024)
                    .collect::<String>()
            })
            .filter(|value| !value.is_empty())
    };
    let automation_id = bstr_property(element, |value| unsafe { value.CurrentAutomationId() });
    let class_name = bstr_property(element, |value| unsafe { value.CurrentClassName() });
    let bounds = property_or(element, |value| unsafe { value.CurrentBoundingRectangle() })
        .and_then(|rect| {
            let native = NativeRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            (native.width() > 0 && native.height() > 0)
                .then(|| screen_rect_to_screenshot(native, state.window_bounds))
        });
    let enabled = property_or(element, |value| unsafe { value.CurrentIsEnabled() })
        .is_some_and(|value| value.as_bool());
    let visible = !property_or(element, |value| unsafe { value.CurrentIsOffscreen() })
        .is_some_and(|value| value.as_bool());
    let keyboard_focusable = property_or(element, |value| unsafe {
        value.CurrentIsKeyboardFocusable()
    })
    .is_some_and(|value| value.as_bool());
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
    };
    append_compact(&item, state);
    state.elements.push(item);

    // SAFETY: element and condition are live COM interfaces.
    let children = unsafe {
        element
            .FindAll(TreeScope_Children, state.condition)
            .map_err(windows_error)?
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
        walk(&child, Some(index), depth.saturating_add(1), state)?;
    }
    Ok(())
}

fn append_compact(element: &UiElement, state: &mut WalkState<'_>) {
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
    use windows::Win32::UI::Accessibility::{
        UIA_ButtonControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    };

    use super::{
        append_compact_with_limit, node_limit_reached, read_control_tree, role_for, UiElement,
        MAX_NODES,
    };
    use crate::NativeRect;

    #[test]
    fn common_notepad_control_types_are_normalized() {
        assert_eq!(role_for(UIA_DocumentControlTypeId), "document");
        assert_eq!(role_for(UIA_EditControlTypeId), "textbox");
        assert_eq!(role_for(UIA_ButtonControlTypeId), "button");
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
        )
        .is_err());
    }
}
