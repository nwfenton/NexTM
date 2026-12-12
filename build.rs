//! Gives the Windows program file its icon.

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/nextm.res");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    // The Microsoft linker takes a compiled resource file as it is.
    if var("CARGO_CFG_TARGET_OS") == "windows" && var("CARGO_CFG_TARGET_ENV") == "msvc" {
        let res = format!("{}/packaging/windows/nextm.res", var("CARGO_MANIFEST_DIR"));
        println!("cargo:rustc-link-arg-bins={res}");
    }
}
