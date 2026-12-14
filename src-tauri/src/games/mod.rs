mod nte;
mod silver_palace;
mod sp_remap;

pub use sp_remap::MeshChecks;

use crate::{
    models::{BuildOutcome, BuildStage, GameId, Progress},
    pipeline::runner::{self, Cancellation, TextEncoding},
    tools::ResolvedTools,
};
use serde::Serialize;
use std::path::Path;

pub trait PrePackHook: Sync {
    fn apply(
        &self,
        tools: &ResolvedTools,
        staging: &Path,
        cancel: &Cancellation,
        progress: Progress<'_>,
    ) -> BuildOutcome<MeshChecks>;
}

#[derive(Serialize)]
pub struct GameProfile {
    pub id: GameId,
    pub display_name: &'static str,
    pub engine_version: &'static str,
    pub expected_root: &'static str,
    pub workspace_folder: &'static str,
    pub default_asset_subpath: &'static str,
    pub tool_layer: &'static str,
    pub hook_name: &'static str,
    pub hook_required: bool,
    pub default_strict: bool,
    #[serde(skip)]
    pub hook: &'static dyn PrePackHook,
}

pub fn profile(game: GameId) -> &'static GameProfile {
    match game {
        GameId::Nte => &nte::PROFILE,
        GameId::SilverPalace => &silver_palace::PROFILE,
    }
}

fn external_hook(
    tool: &Path,
    staging: &Path,
    encoding: TextEncoding,
    cancel: &Cancellation,
    progress: Progress<'_>,
) -> BuildOutcome<()> {
    progress.info(
        BuildStage::PrePackFix,
        28,
        format!("启动 {}", tool.display()),
    );
    runner::run(tool, &[staging.as_os_str()], encoding, cancel, |line, _| {
        if !line.trim().is_empty() {
            progress.info(BuildStage::PrePackFix, 40, line);
        }
    })?
    .ensure_success("预打包修复失败")
}

pub use silver_palace::detected_output;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registered_profiles_and_optional_hook() {
        let nte = profile(GameId::Nte);
        assert_eq!(
            (nte.display_name, nte.engine_version, nte.expected_root),
            ("NTE 异环", "UE5_6", "HT/Content")
        );
        assert!(nte.default_strict && nte.hook_required);
        let sp = profile(GameId::SilverPalace);
        assert_eq!(
            (sp.engine_version, sp.expected_root, sp.tool_layer),
            ("UE5_4", "SilverPalace/Content", "sp")
        );
        assert!(!sp.hook_required);
        let warnings = std::sync::Mutex::new(Vec::new());
        sp.hook
            .apply(
                &ResolvedTools {
                    retoc: "retoc.exe".into(),
                    hook: None,
                    sp_maps: None,
                },
                Path::new("."),
                &Cancellation::default(),
                Progress(&|e| warnings.lock().unwrap().push(e)),
            )
            .unwrap();
        let events = warnings.lock().unwrap();
        assert_eq!(events[0].level, crate::models::Level::Warning);
        assert!(events[0].line.contains("vanilla_ue54.usmap"));
        assert!(events[0].line.contains("SilverPalace.usmap"));
    }
}
