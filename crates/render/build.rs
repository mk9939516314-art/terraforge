use std::{env, process::Command};
fn main() {
    let out = env::var("OUT_DIR").unwrap();
    for s in ["tri.vert", "tri.frag"] {
        println!("cargo:rerun-if-changed=shaders/{s}");
        let ok = Command::new("glslangValidator")
            .args([
                "-V",
                &format!("shaders/{s}"),
                "-o",
                &format!("{out}/{s}.spv"),
            ])
            .status()
            .expect("glslangValidator not installed");
        assert!(ok.success());
    }
}
