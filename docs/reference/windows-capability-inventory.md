# Windows Capability Inventory

<!-- generated; do not edit -->

ADH version: `0.1.0`

## Ready methods

| Method | Readiness |
|---|---|
| `connect` | ready |
| `list_windows` | ready |
| `get_window` | ready |
| `launch_app` | ready |
| `observe` | ready |
| `click` | ready |
| `type_text` | ready |
| `press_key` | ready |
| `scroll` | ready |

## Unavailable methods

| Method | Reason |
|---|---|
| `list_apps` | `not_in_windows_first_usable` |
| `focus_window` | `not_in_windows_first_usable` |
| `double_click` | `not_in_windows_first_usable` |
| `perform_secondary` | `not_in_windows_first_usable` |
| `set_value` | `not_in_windows_first_usable` |
| `drag` | `not_in_windows_first_usable` |
| `verify` | `not_in_windows_first_usable` |

## Ready options

| Option | Values |
|---|---|
| `action.delivery` | `auto`, `foreground` |
| `action.verify` | `auto`, `none` |
| `click.target` | `element`, `point` |
| `type_text.target` | `element`, `window` |
| `press_key.input` | `key`, `keys` |
| `scroll.target` | `element`, `point`, `window_center` |

## Unavailable options

| Option | Reason |
|---|---|
| `observe.include_actions` | `not_in_windows_first_usable` |
| `action.delivery.background` | `not_in_windows_first_usable` |
| `action.verify.tree` | `not_in_windows_first_usable` |
| `action.verify.screenshot` | `not_in_windows_first_usable` |
