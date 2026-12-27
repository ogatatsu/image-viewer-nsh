//! Runs the app on the machine's native backend.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use nsh_platform_windows as platform;
fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::run_app(
        // The same theme file nsh.json names, for a plain `cargo run`.
        platform::AppSource::Rust(
            platform::Root::of::<nsh_app_image_viewer_nsh::App>().tokens(
                nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("theme.json"),
            ),
        ),
        platform::AppOptions {
            title: "漫画ビューア".to_owned(),
            app_id: "com.ogata.image-viewer-nsh".to_owned(),
            // A second start opens its files in the running window. A run
            // with its own data directory (a test) is an app of its own.
            single_instance: std::env::var_os("IMAGE_VIEWER_DATA").is_none(),
            size: (1280, 860),
            ..Default::default()
        },
    )
}
