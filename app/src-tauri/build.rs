fn main() {
    // the UI is embedded into the binary at compile time: rebuild whenever any file in it changes
    // (including newly added files, which otherwise could be missing from the embedded assets)
    println!("cargo:rerun-if-changed=../ui");
    tauri_build::build()
}
