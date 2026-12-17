use bevy::prelude::*;
use newt_ui::NewtUiPlugin;

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!(
            "newt-app {} (backend: {})",
            env!("CARGO_PKG_VERSION"),
            newt_sys_backend_label()
        );
        return;
    }

    let engine =
        newt_engine::create_default_engine().expect("failed to initialize Newt inference engine");

    App::new()
        .add_plugins(DefaultPlugins.set(newt_ui::window_plugin()))
        .add_plugins(NewtUiPlugin::new(engine))
        .run();
}

fn newt_sys_backend_label() -> &'static str {
    if cfg!(feature = "metal") {
        "metal"
    } else if cfg!(feature = "cuda") {
        "cuda"
    } else if cfg!(feature = "rocm") {
        "rocm"
    } else if cfg!(feature = "vulkan") {
        "vulkan"
    } else if cfg!(feature = "dynamic-backends") {
        "dynamic"
    } else {
        "cpu"
    }
}
