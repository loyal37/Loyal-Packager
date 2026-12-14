use super::*;

struct MorphTargetPatch;
pub(super) static PROFILE: GameProfile = GameProfile {
    id: GameId::Nte,
    display_name: "NTE 异环",
    engine_version: "UE5_6",
    expected_root: "HT/Content",
    workspace_folder: "NTE",
    default_asset_subpath: "HT/Content/Characters",
    tool_layer: "nte",
    hook_name: "NteMorphTargetPatch.exe",
    hook_required: true,
    default_strict: true,
    hook: &MorphTargetPatch,
};

impl PrePackHook for MorphTargetPatch {
    fn apply(
        &self,
        tools: &ResolvedTools,
        staging: &Path,
        cancel: &Cancellation,
        progress: Progress<'_>,
    ) -> BuildOutcome<MeshChecks> {
        external_hook(
            tools
                .hook
                .as_deref()
                .ok_or("缺少 NteMorphTargetPatch.exe。")?,
            staging,
            TextEncoding::Gbk,
            cancel,
            progress,
        )?;
        Ok(MeshChecks::default())
    }
}
