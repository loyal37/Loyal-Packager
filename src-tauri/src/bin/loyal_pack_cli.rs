use clap::Parser;
use loyal_packager_lib::{
    models::{BuildOptions, GameId, Progress},
    pipeline::{build::build, runner::Cancellation},
    tools::ToolLocator,
};
use std::{process::ExitCode, sync::Arc};

#[derive(Parser)]
#[command(
    name = "loyal_pack_cli",
    version,
    about = "Build and verify a three-file Unreal IoStore mod"
)]
struct Args {
    /// Game profile: nte or silver_palace.
    #[arg(long)]
    game: GameId,
    #[arg(long)]
    source: String,
    #[arg(long)]
    output: String,
    #[arg(long)]
    name: String,
    /// Advance an _P patch rank using existing containers.
    #[arg(long)]
    auto_number: bool,
    /// Allow a failed retoc verify for Silver Palace. NTE always verifies strictly.
    #[arg(long)]
    no_strict_verify: bool,
}

#[cfg(windows)]
fn register_cancel(cancel: Arc<Cancellation>) -> Result<(), String> {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::Console::{
        SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT,
    };
    static CURRENT: OnceLock<Arc<Cancellation>> = OnceLock::new();
    unsafe extern "system" fn handle_signal(event: u32) -> i32 {
        if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            if let Some(cancel) = CURRENT.get() {
                cancel.cancel();
                return 1;
            }
        }
        0
    }
    CURRENT
        .set(cancel)
        .map_err(|_| "取消处理程序已注册。".to_owned())?;
    if unsafe { SetConsoleCtrlHandler(Some(handle_signal), 1) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

#[cfg(not(windows))]
fn register_cancel(cancel: Arc<Cancellation>) -> Result<(), String> {
    ctrlc::set_handler(move || cancel.cancel()).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args = Args::parse();
    let options = BuildOptions {
        game: args.game,
        source_dir: args.source,
        output_dir: args.output,
        mod_name: args.name,
        auto_number: args.auto_number,
        verify_strict: !args.no_strict_verify,
    };
    let cancel = Arc::new(Cancellation::default());
    if let Err(e) = register_cancel(cancel.clone()) {
        eprintln!("无法注册取消处理程序：{e}");
        return ExitCode::FAILURE;
    }
    let events = |event: loyal_packager_lib::models::BuildProgress| {
        println!(
            "[{:>3}%] {:?} [{:?}] {}",
            event.percent, event.stage, event.level, event.line
        );
    };
    match build(
        &options,
        &ToolLocator::discover(None),
        None,
        &cancel,
        Progress(&events),
    ) {
        Ok(result) => {
            for path in [result.pak, result.utoc, result.ucas] {
                println!("{}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(_) => ExitCode::FAILURE,
    }
}
