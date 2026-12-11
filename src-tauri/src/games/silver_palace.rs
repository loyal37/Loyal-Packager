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
        tool: Option<&Path>,
        staging: &Path,
        cancel: &Cancellation,
        progress: Progress<'_>,
    ) -> BuildOutcome<()> {
        cancel.check()?;
        if let Some(tool) = tool {
            return external_hook(tool, staging, TextEncoding::Utf8, cancel, progress);
        }
        progress.info(
            BuildStage::PrePackFix,
            28,
            "UE5.4 魔改修复钩子已预留，跳过可选修复。",
        );
        Ok(())
    }
}

pub fn detected_output(game: GameId) -> Option<PathBuf> {
    let path =
        PathBuf::from(r"E:\SilverPalaceLauncherCN\Silver Palace\SilverPalace\Content\Paks\MOD");
    (game == GameId::SilverPalace && path.is_dir()).then_some(path)
}
