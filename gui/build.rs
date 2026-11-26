//! Gives rvt-gui.exe the app's icon (../assets/rvt.ico); the writer is
//! ../build/icon_res.rs, shared with the command line's build script.

include!("../build/icon_res.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../build/icon_res.rs");
    embed_icon("../assets/rvt.ico");
}
