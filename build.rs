fn main() {
    println!("cargo:rerun-if-changed=assets/Reforged.ico");
    if cfg!(windows) {
        let dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let rc = dir.join("icon.rc");
        let res = dir.join("icon.res");
        std::fs::write(&rc, "1 ICON \"assets/Reforged.ico\"").unwrap();
        let rc_tool = std::process::Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&res)
            .arg(rc)
            .status()
            .unwrap();
        assert!(rc_tool.success());
        println!("cargo:rustc-link-arg-bin=reforged={}", res.display());
    }
}
