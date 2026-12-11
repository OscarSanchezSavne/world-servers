mod ui;
mod visualizer;
mod core;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    
    let exe_dir = std::env::current_exe()?
        .parent()
        .unwrap()
        .to_path_buf();

    let asset_root = if exe_dir.join("assets").exists() {
        exe_dir
    } else if let Ok(appdir) = std::env::var("APPDIR") {
        std::path::PathBuf::from(appdir).join("usr/share/worldservers")
    } else {
        exe_dir.join("../../AppDir/usr/share/worldservers")
    };

    unsafe{
        std::env::set_var("BEVY_ASSET_ROOT", asset_root.to_string_lossy().to_string());
    }

    core::system::setup::init_config(None);
    let args: Vec<_> = std::env::args_os().collect();
    if let Some(index) = args.iter().position(|arg| arg == "--active-profile") {
        if let Some(path) = args.get(index + 1) {
            core::system::setup::set_active_profile(Some(path.into()));
        }
    }
    visualizer::my_world_lifecycle::big_bang();
    Ok(())
    
}
