# Windows Capability Inventory

<!-- generated; do not edit -->

ADH version: `0.1.10`

## Ready methods

| Method | Readiness |
|---|---|
| `connect` | ready |
| `list_apps` | ready |
| `list_displays` | ready |
| `get_display` | ready |
| `list_windows` | ready |
| `get_window` | ready |
| `launch_app` | ready |
| `focus_window` | ready |
| `observe` | ready |
| `observe_desktop` | ready |
| `project_to_desktop` | ready |
| `click` | ready |
| `double_click` | ready |
| `hover` | ready |
| `perform_secondary` | ready |
| `type_text` | ready |
| `set_value` | ready |
| `press_key` | ready |
| `press_global_key` | ready |
| `scroll` | ready |
| `drag` | ready |
| `drag_desktop` | ready |
| `verify` | ready |

## Unavailable methods

| Method | Reason |
|---|---|

## Ready options

| Option | Values |
|---|---|
| `action.delivery` | `auto`, `foreground` |
| `action.verify` | `auto`, `none` |
| `observe.include_actions` | `false`, `true` |
| `click.target` | `element`, `point`, `observed_point` |
| `double_click.target` | `element`, `point` |
| `hover.target` | `element`, `point`, `observed_point` |
| `perform_secondary.target` | `element_action` |
| `type_text.target` | `element`, `window` |
| `set_value.target` | `element` |
| `press_key.input` | `key`, `keys` |
| `scroll.target` | `element`, `point`, `window_center` |
| `drag.target` | `point_pair` |
| `drag_desktop.target` | `display_point_pair` |
| `press_global_key.guard` | `current_foreground`, `expected_foreground` |
| `verify.condition` | `text_visible`, `tree_contains`, `window_title_contains`, `element_exists`, `element_enabled`, `element_focused` |

## Unavailable options

| Option | Reason |
|---|---|
| `action.delivery.background` | `not_in_windows_first_usable` |
| `action.verify.tree` | `not_in_windows_first_usable` |
| `action.verify.screenshot` | `not_in_windows_first_usable` |
