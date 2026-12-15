// Empty on purpose: it only gives the crate an `OUT_DIR`, which
// `tauri::include_image!` needs. Never `tauri_build` here: it belongs to the
// app binary, and it would write `gen/` into a git checkout of this library.
fn main() {}
