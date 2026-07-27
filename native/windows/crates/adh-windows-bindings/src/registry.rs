use std::io;
use std::path::Path;

use crate::sys;

pub fn read_current_user_registry_string(
    subkey: &str,
    value_name: &str,
) -> io::Result<Option<String>> {
    sys::read_current_user_registry_string(subkey, value_name)
}

pub fn read_current_user_registry_string_value(
    subkey: &str,
    value_name: &str,
) -> io::Result<Option<(String, bool)>> {
    sys::read_current_user_registry_string_value(subkey, value_name)
}

pub fn set_current_user_registry_string(
    subkey: &str,
    value_name: &str,
    value: &str,
) -> io::Result<()> {
    sys::set_current_user_registry_string(subkey, value_name, value)
}

pub fn set_current_user_registry_expand_string(
    subkey: &str,
    value_name: &str,
    value: &str,
) -> io::Result<()> {
    sys::set_current_user_registry_expand_string(subkey, value_name, value)
}

pub fn set_current_user_registry_dword(
    subkey: &str,
    value_name: &str,
    value: u32,
) -> io::Result<()> {
    sys::set_current_user_registry_dword(subkey, value_name, value)
}

pub fn delete_current_user_registry_tree(subkey: &str) -> io::Result<()> {
    sys::delete_current_user_registry_tree(subkey)
}

pub fn broadcast_environment_change() -> io::Result<()> {
    sys::broadcast_environment_change()
}

pub fn schedule_delete_on_reboot(path: &Path) -> io::Result<()> {
    sys::schedule_delete_on_reboot(path)
}
