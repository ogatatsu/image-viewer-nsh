//! Embeds the app's icon in the executable, as resource 1: the one NSH shows
//! in the window and the taskbar, and Explorer on the file.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_resource::compile("assets/app.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("embed the icon");
    }
}
