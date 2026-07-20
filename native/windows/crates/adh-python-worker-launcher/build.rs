include!("../../build/windows_version.rs");

fn main() {
    embed_windows_version(
        "adh-python-worker",
        "Agent Desktop Harness trusted Python worker",
    );
}
