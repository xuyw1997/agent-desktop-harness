use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub fn embed_windows_version(binary: &str, description: &str) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set");
    let mut parts = version
        .split('.')
        .map(|part| part.parse::<u16>().unwrap_or(0))
        .collect::<Vec<_>>();
    parts.resize(4, 0);
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let rc_path = out_dir.join(format!("{binary}-version.rc"));
    let res_path = out_dir.join(format!("{binary}-version.res"));
    let original_filename = format!("{binary}.exe");
    let rc = format!(
        r#"1 VERSIONINFO
FILEVERSION {0},{1},{2},{3}
PRODUCTVERSION {0},{1},{2},{3}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "ADH Project\0"
      VALUE "FileDescription", "{4}\0"
      VALUE "FileVersion", "{5}\0"
      VALUE "InternalName", "{6}\0"
      VALUE "OriginalFilename", "{7}\0"
      VALUE "ProductName", "Agent Desktop Harness\0"
      VALUE "ProductVersion", "{5}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        parts[0], parts[1], parts[2], parts[3], description, version, binary, original_filename
    );
    fs::write(&rc_path, rc).expect("write VERSIONINFO resource");
    let status = Command::new("rc.exe")
        .arg("/nologo")
        .arg(format!("/fo{}", res_path.display()))
        .arg(&rc_path)
        .status()
        .expect("run Windows resource compiler rc.exe");
    assert!(status.success(), "rc.exe failed to compile VERSIONINFO");
    println!("cargo:rustc-link-arg-bin={binary}={}", res_path.display());
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
}
