//! Seeded form 10: writes the source into OUT_DIR.
fn main() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("gen.rs");
    let src = "#[allow(clippy::disallowed_methods)]\npub fn f() -> String {\n    String::new()\n}\n";
    std::fs::write(out, src).expect("write");
}
