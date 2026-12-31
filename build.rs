fn main() {
    println!("cargo:rerun-if-changed=app.res");
    println!(
        "cargo:rustc-link-arg={}\\app.res",
        env!("CARGO_MANIFEST_DIR")
    );
}
