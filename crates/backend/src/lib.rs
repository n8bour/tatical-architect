//! Tauri-free native backend for FM27 Tactical Architect.
//!
//! Preserves all 7 native capabilities previously exposed via `src-tauri/src/main.rs`:
//! - FM27 `.fm` save discovery and `fmsave` export (managed squad + cached full scouting DB)
//! - Persistent TCP line-protocol client to the in-game BepInEx bridge (`127.0.0.1:27029`)
//! - Steam `libraryfolders.vdf` lookup & embedded `TacticalBibleBridge.dll` installer
//! - Persistent JSON state storage & legacy `fm27tb.v1` / `.fm27tb.json` backup import
//! - OS URL launcher (`https://` validated) and native file/folder dialogs

pub mod bridge;
pub mod os;
pub mod plugin;
pub mod save;
pub mod snapshots;
pub mod storage;
mod tool_path;

pub use bridge::{bridge_call, is_mutating_cmd, BridgeClient, BridgeClientError, BRIDGE_PORT};
pub use os::{
    open_path, open_url, pick_folder, pick_open_file, pick_save_file, validate_https_url, OsError,
};
pub use plugin::{
    fm_dir, parse_vdf_library_paths, plugin_install, plugin_path, plugin_status, PluginError,
    PluginStatus, PLUGIN_VERSION,
};
pub use save::{
    auto_update_fmsave_if_due, export_save, export_save_db, fmsave_update_due, latest_save,
    read_scout_db_bin_cache, save_dirs, save_needs_reload, scout_db_cache_key, update_fmsave,
    write_scout_db_bin_cache, SaveDb, SaveExport, SaveInfo,
};
pub use snapshots::{
    list_scout_snapshots, read_scout_snapshot, write_scout_snapshot, SNAPSHOTS_KEPT,
};
pub use storage::{
    app_data_dir, import_legacy_file, parse_legacy_backup, LegacyBackup, StateStore, StorageError,
};
