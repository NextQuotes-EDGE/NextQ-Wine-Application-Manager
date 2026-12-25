#[tauri::command]
async fn get_runtime_status() -> nextq_runtime_adapter::RuntimeStatus {
    nextq_runtime_adapter::discover_runtime_status().await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_runtime_status])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
