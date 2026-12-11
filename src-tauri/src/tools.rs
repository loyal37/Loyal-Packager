use crate::{
    games::profile,
    models::{BuildOutcome, GameId},
};
use serde::Serialize;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub fn app_root() -> io::Result<PathBuf> {
    let exe = env::current_exe().ok();
    let cwd = env::current_dir().ok();
    let exe_dir = exe.as_deref().and_then(Path::parent);
    for base in [exe_dir, cwd.as_deref()].into_iter().flatten() {
        if let Some(project) = base
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "src-tauri"))
            .and_then(Path::parent)
        {
            return Ok(project.to_path_buf());
        }
    }
    if let Some(dir) = exe_dir {
        return Ok(dir.to_path_buf());
    }
    env::current_dir()
}

pub fn ensure_default_workspace(game: GameId) -> io::Result<PathBuf> {
    let p = profile(game);
    let workspace_root = app_root()?.join("workspace").join(p.workspace_folder);
    let leaf = workspace_root.join(p.default_asset_subpath);
    fs::create_dir_all(&leaf)?;
    Ok(workspace_root)
}

#[derive(Debug, Serialize)]
pub struct ToolHealth {
    pub name: &'static str,
    pub path: Option<PathBuf>,
    pub required: bool,
}

pub struct ResolvedTools {
    pub retoc: PathBuf,
    pub hook: Option<PathBuf>,
}

pub struct ToolLocator {
    roots: Vec<PathBuf>,
}

impl ToolLocator {
    pub fn discover(resource_dir: Option<&Path>) -> Self {
        let mut roots = Vec::new();
        let exe = env::current_exe().ok();
        let cwd = env::current_dir().ok();
        let exe_dir = exe.as_deref().and_then(Path::parent);
        for base in [exe_dir, resource_dir, cwd.as_deref()]
            .into_iter()
            .flatten()
        {
            roots.push(base.join("tools"));
            roots.push(base.join("_up_/tools"));
        }
        for base in [cwd.as_deref(), exe_dir].into_iter().flatten() {
            if let Some(project) = base
                .ancestors()
                .find(|p| p.file_name().is_some_and(|n| n == "src-tauri"))
                .and_then(Path::parent)
            {
                roots.push(project.join("tools"));
            }
        }
        #[cfg(debug_assertions)]
        if let Some(project) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
            roots.push(project.join("tools"));
        }
        Self { roots }
    }

    pub fn health(&self, game: GameId) -> Vec<ToolHealth> {
        let p = profile(game);
        let candidates = [p.tool_layer, "common"]
            .into_iter()
            .flat_map(|layer| {
                self.roots
                    .iter()
                    .map(move |r| r.join(layer).join("retoc.exe"))
            })
            .filter(|p| p.is_file());
        let oodle_name = "oo2core_9_win64.dll";
        let retoc = candidates
            .clone()
            .find(|p| p.with_file_name(oodle_name).is_file())
            .or_else(|| candidates.into_iter().next());
        let oodle = retoc
            .as_ref()
            .map(|p| p.with_file_name(oodle_name))
            .filter(|p| p.is_file());
        let hook = self
            .roots
            .iter()
            .map(|r| r.join(p.tool_layer).join(p.hook_name))
            .find(|p| p.is_file());
        vec![
            ToolHealth {
                name: "retoc.exe",
                path: retoc,
                required: true,
            },
            ToolHealth {
                name: oodle_name,
                path: oodle,
                required: true,
            },
            ToolHealth {
                name: p.hook_name,
                path: hook,
                required: p.hook_required,
            },
        ]
    }

    pub fn resolve(&self, game: GameId) -> BuildOutcome<ResolvedTools> {
        let mut rows = self.health(game);
        for row in &rows {
            if row.required && row.path.is_none() {
                return Err(format!("缺少工具 {}，请检查 tools/{}/ 和 tools/common/。Oodle DLL 应与 retoc.exe 同目录。", row.name, profile(game).tool_layer).into());
            }
        }
        Ok(ResolvedTools {
            retoc: rows[0].path.take().unwrap(),
            hook: rows[2].path.take(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn finds_portable_overlays_and_a_colocated_runtime() {
        let tmp = tempfile::tempdir().unwrap();
        for f in [
            "portable/common/retoc.exe",
            "dev/common/retoc.exe",
            "dev/common/oo2core_9_win64.dll",
            "dev/nte/NteMorphTargetPatch.exe",
            "portable/sp/SpPrePackPatch.exe",
        ] {
            let path = tmp.path().join(f);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, []).unwrap();
        }
        let locator = ToolLocator {
            roots: vec![tmp.path().join("portable"), tmp.path().join("dev")],
        };
        let nte = locator.resolve(GameId::Nte).unwrap();
        assert_eq!(nte.retoc, tmp.path().join("dev/common/retoc.exe"));
        assert_eq!(
            nte.hook.unwrap(),
            tmp.path().join("dev/nte/NteMorphTargetPatch.exe")
        );
        assert_eq!(
            locator.resolve(GameId::SilverPalace).unwrap().hook.unwrap(),
            tmp.path().join("portable/sp/SpPrePackPatch.exe")
        );
    }
}
