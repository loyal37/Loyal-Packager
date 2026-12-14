use super::*;
use std::path::PathBuf;

struct SilverPalacePatch;
pub(super) static PROFILE: GameProfile = GameProfile {
    id: GameId::SilverPalace,
    display_name: "Silver Palace",
    engine_version: "UE5_4",
    expected_root: "SilverPalace/Content",
    workspace_folder: "SP",
    default_asset_subpath: "SilverPalace/Content",
    tool_layer: "sp",
    hook_name: "SpPrePackPatch.exe",
    hook_required: false,
    default_strict: true,
    hook: &SilverPalacePatch,
};

impl PrePackHook for SilverPalacePatch {
    fn apply(
        &self,
        tools: &ResolvedTools,
        staging: &Path,
        cancel: &Cancellation,
        progress: Progress<'_>,
    ) -> BuildOutcome<MeshChecks> {
        cancel.check()?;
        let mut checks = MeshChecks::default();
        if let Some(maps) = &tools.sp_maps {
            checks = sp_remap::apply(maps, staging, cancel, progress)?;
        } else if tools.hook.is_none() {
            progress.emit(
                BuildStage::PrePackFix,
                28,
                crate::models::Level::Warning,
                "未启用属性重映射和骨骼网格修复。请将 vanilla_ue54.usmap 和 SilverPalace.usmap 放入 tools/sp/。",
            );
        }
        cancel.check()?;
        if let Some(tool) = tools.hook.as_deref() {
            external_hook(tool, staging, TextEncoding::Utf8, cancel, progress)?;
        }
        Ok(checks)
    }
}

pub fn detected_output(game: GameId) -> Option<PathBuf> {
    let path =
        PathBuf::from(r"E:\SilverPalaceLauncherCN\Silver Palace\SilverPalace\Content\Paks\MOD");
    (game == GameId::SilverPalace && path.is_dir()).then_some(path)
}
