use anyhow::Result;

mod commands;
#[cfg(feature = "color")]
mod color;
#[cfg(not(feature = "color"))]
#[path = "color_disabled.rs"]
mod color;

/// Optional features this build was compiled with, so the frontend can hide what is missing.
#[tauri::command]
fn enabled_features() -> Vec<&'static str> {
    let mut features = Vec::new();
    if cfg!(feature = "color") {
        features.push("color");
    }
    features
}

#[tauri::command]
fn check_config_exists() -> bool {
    printspots_core::config::check_config_exists()
}

#[tauri::command]
fn check_pallettes_exists() -> Result<i32, String> {
    printspots_core::config::check_pallettes_exists().map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            check_config_exists,
            check_pallettes_exists,
            enabled_features,
            commands::save_printer_profile,
            commands::get_printer_profiles,
            commands::generate_calibration,
            commands::save_palette,
            commands::get_palettes,
            commands::save_wizard_progress,
            commands::load_wizard_progress,
            commands::clear_wizard_progress,
            commands::show_in_folder,
            commands::import_image,
            commands::generate_prediction,
            commands::generate_3mf,
            commands::save_project_config,
            commands::load_project_from_file,
            commands::read_project_image,
            #[cfg(feature = "color")]
            color::save_multi_filament_palette,
            #[cfg(feature = "color")]
            color::get_multi_filament_palettes,
            #[cfg(feature = "color")]
            color::generate_color_calibration,
            commands::generate_label_3mf,
            commands::read_file_as_base64,
            ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
