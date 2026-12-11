use crate::{
    games::{detected_output, profile, GameProfile},
    models::*,
    pipeline::{build::build, naming::resolve_output_name, runner::Cancellation, validate},
    settings::{settings_path, Settings},
    tools::{ensure_default_workspace, ToolHealth, ToolLocator},
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

#[derive(Default)]
struct JobState {
    active: Option<Arc<Cancellation>>,
    closing: bool,
}
#[derive(Default)]
struct Jobs {
    state: Mutex<JobState>,
    idle: Condvar,
}

struct ActiveJob(Arc<Jobs>);
impl Drop for ActiveJob {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().active = None;
        self.0.idle.notify_all();
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn load_settings() -> Result<Settings, String> {
    let mut settings = settings_path()
        .and_then(|p| Settings::load_from(&p))
        .map_err(|e| e.to_string())?;
    for game in [GameId::Nte, GameId::SilverPalace] {
        if let Ok(default_dir) = ensure_default_workspace(game) {
            if let Some(entry) = settings.games.get_mut(&game) {
                if entry.source_dir.trim().is_empty() {
                    entry.source_dir = default_dir.to_string_lossy().into_owned();
                }
            }
        }
    }
    Ok(settings)
}

#[tauri::command]
fn default_workspace(game: GameId) -> Result<String, String> {
    ensure_default_workspace(game)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_asset_drop_dir(app: AppHandle, path: String, game: GameId) -> Result<(), String> {
    blocking(move || {
        let base = Path::new(&path);
        if !base.is_dir() {
            return Err("目录不存在。".into());
        }
        let leaf = base.join(profile(game).default_asset_subpath);
        let target = if leaf.is_dir() { leaf } else { base.to_path_buf() };
        let absolute = std::path::absolute(&target).map_err(|e| e.to_string())?;
        app.opener()
            .open_path(absolute.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn save_settings(settings: Settings) -> Result<(), String> {
    blocking(move || {
        settings_path()
            .and_then(|p| settings.save_to(&p))
            .map_err(|e| e.to_string())
    })
    .await
}

#[derive(Serialize)]
struct GameInfo {
    profile: &'static GameProfile,
    tools: Vec<ToolHealth>,
    detected_output: Option<PathBuf>,
}

#[tauri::command]
async fn game_info(app: AppHandle, game: GameId) -> Result<GameInfo, String> {
    let resources = app.path().resource_dir().ok();
    blocking(move || {
        Ok(GameInfo {
            profile: profile(game),
            tools: ToolLocator::discover(resources.as_deref()).health(game),
            detected_output: detected_output(game),
        })
    })
    .await
}

#[tauri::command]
async fn scan_source_dir(path: String, game: GameId) -> Result<ScanReport, String> {
    blocking(move || validate::scan_source_dir(Path::new(&path), game).map_err(|e| e.to_string()))
        .await
}

#[tauri::command]
async fn preview_output(
    output_dir: String,
    mod_name: String,
    auto_number: bool,
) -> Result<OutputPreview, String> {
    blocking(move || {
        validate::validate_name(&mod_name).map_err(|e| e.to_string())?;
        Ok(resolve_output_name(
            Path::new(&output_dir),
            &mod_name,
            auto_number,
        ))
    })
    .await
}

#[tauri::command]
fn is_directory(path: String) -> bool {
    Path::new(&path).is_dir()
}

#[tauri::command]
async fn open_directory(app: AppHandle, path: String) -> Result<(), String> {
    blocking(move || {
        let p = Path::new(&path);
        if !p.is_dir() {
            return Err("目录不存在。".into());
        }
        let absolute = std::path::absolute(p).map_err(|e| e.to_string())?;
        app.opener()
            .open_path(absolute.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn start_build(
    app: AppHandle,
    jobs: State<'_, Arc<Jobs>>,
    options: BuildOptions,
    approved: Vec<String>,
    on_event: Channel<BuildProgress>,
) -> Result<BuildResult, String> {
    let cancel = Arc::new(Cancellation::default());
    let guard = {
        let mut state = jobs.state.lock().unwrap();
        if state.closing || state.active.is_some() {
            return Err("当前工作台正在处理其他操作。".into());
        }
        state.active = Some(cancel.clone());
        ActiveJob(jobs.inner().clone())
    };
    let resources = app.path().resource_dir().ok();
    blocking(move || {
        let _guard = guard;
        let locator = ToolLocator::discover(resources.as_deref());
        build(
            &options,
            &locator,
            Some(&approved),
            &cancel,
            Progress(&|event| {
                let _ = on_event.send(event);
            }),
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn cancel_build(jobs: State<'_, Arc<Jobs>>) -> Result<(), String> {
    let active = jobs.state.lock().unwrap().active.clone();
    blocking(move || {
        if let Some(cancel) = active {
            cancel.cancel();
        }
        Ok(())
    })
    .await
}

#[tauri::command]
fn close_workspace(app: AppHandle) {
    let jobs = app.state::<Arc<Jobs>>().inner().clone();
    let active = {
        let mut state = jobs.state.lock().unwrap();
        if state.closing {
            return;
        }
        state.closing = true;
        state.active.clone()
    };
    std::thread::spawn(move || {
        if let Some(cancel) = active {
            cancel.cancel();
            drop(
                jobs.idle
                    .wait_while(jobs.state.lock().unwrap(), |s| s.active.is_some())
                    .unwrap(),
            );
        }
        app.exit(0);
    });
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::new(Jobs::default()))
        .invoke_handler(tauri::generate_handler![
            load_settings,
            save_settings,
            default_workspace,
            game_info,
            scan_source_dir,
            preview_output,
            is_directory,
            open_directory,
            open_asset_drop_dir,
            start_build,
            cancel_build,
            close_workspace
        ])
        .build(tauri::generate_context!())
        .expect("Loyal Packager 启动失败")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if app
                    .state::<Arc<Jobs>>()
                    .state
                    .lock()
                    .unwrap()
                    .active
                    .is_some()
                {
                    api.prevent_exit();
                    close_workspace(app.clone());
                }
            }
        });
}
