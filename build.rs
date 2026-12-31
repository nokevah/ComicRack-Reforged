use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    println!("cargo:rerun-if-changed=assets/Reforged.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let numeric = version.replace('.', ",");
    for bin in ["reforged", "reforged-cli"] {
        let rc = dir.join(format!("{bin}.rc"));
        let res = dir.join(format!("{bin}.res"));
        fs::write(&rc, format!(r#"
1 ICON "assets/Reforged.ico"
1 VERSIONINFO
FILEVERSION {numeric},0
PRODUCTVERSION {numeric},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "ProductName", "ComicRack Reforged"
   VALUE "ProductVersion", "{version}"
   VALUE "FileVersion", "{version}"
   VALUE "FileDescription", "ComicRack Reforged ({bin})"
   VALUE "OriginalFilename", "{bin}.exe"
   VALUE "InternalName", "{bin}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#)).unwrap();
        let status = Command::new("rc.exe").args(["/nologo", "/fo"])
            .arg(&res).arg(rc).status().expect("Windows SDK rc.exe is required");
        assert!(status.success());
        println!("cargo:rustc-link-arg-bin={bin}={}", res.display());
    }
}
