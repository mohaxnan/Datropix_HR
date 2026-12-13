//! Windows development machines only: gives the `api` binary the 8 MiB main-thread stack Linux has.
//! The MSVC default is 1 MiB, and an unoptimised build overflows it while building the router (T-0132 first live run).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=api=/STACK:8388608");
    }
}
