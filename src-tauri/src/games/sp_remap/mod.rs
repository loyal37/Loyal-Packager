//! Silver Palace's native pre-pack fix. The only paths opened for writing
//! are split legacy packages from the pipeline's private staging manifest.
mod binary;
mod header;
mod native_structs;
mod uasset;
mod unversioned;
mod usmap;
mod zen;

pub use zen::MeshChecks;

use crate::{
    models::{BuildOutcome, BuildStage::PrePackFix, GameId, Level, Progress},
    pipeline::{runner::Cancellation, validate},
    tools::SpMaps,
};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
};
use unversioned::{Drops, Mapping};
use usmap::Schema;

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Debug)]
struct Report {
    scanned: usize,
    tagged: usize,
    unchanged: usize,
    exports: usize,
    meshes: usize,
    scales: usize,
    outline_vertices: usize,
    checks: MeshChecks,
    dropped: Drops,
    warnings: BTreeSet<String>,
}

struct Remapper<'a> {
    maps: Mapping<'a>,
    differences: HashMap<String, bool>,
    report: Report,
}

impl<'a> Remapper<'a> {
    fn new(from: &'a Schema, to: &'a Schema) -> Self {
        Self {
            maps: Mapping { from, to },
            differences: HashMap::new(),
            report: Report::default(),
        }
    }

    fn differs(&mut self, key: &str) -> Result<bool> {
        if let Some(&changed) = self.differences.get(key) {
            return Ok(changed);
        }
        let changed = self.maps.from.differs(self.maps.to, key)?;
        self.differences.insert(key.to_owned(), changed);
        Ok(changed)
    }

    fn run(mut self, staging: &Path, cancel: &Cancellation) -> BuildOutcome<Report> {
        let files = validate::manifest(staging, GameId::SilverPalace, cancel)?.files;
        let extension =
            |p: &Path, ext: &str| p.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext));
        let mut pairs = HashMap::new();
        for path in &files {
            cancel.check()?;
            if extension(path, "uexp")
                && pairs
                    .insert(path.to_string_lossy().to_lowercase(), path)
                    .is_some()
            {
                return Err(format!("重复的 .uexp：{}", path.display()).into());
            }
        }
        for file in files.iter().filter(|p| extension(p, "uasset")) {
            cancel.check()?;
            self.report.scanned += 1;
            let asset = staging.join(file);
            let mut header =
                fs::read(&asset).map_err(|e| format!("读取 {} 失败：{e}", file.display()))?;
            let Some(package) =
                uasset::Package::parse(&header).map_err(|e| format!("{}：{e}", file.display()))?
            else {
                self.report.tagged += 1;
                continue;
            };
            let key = file.with_extension("uexp").to_string_lossy().to_lowercase();
            let exports = staging.join(
                pairs
                    .get(&key)
                    .ok_or_else(|| format!("{} 缺少同名 .uexp", file.display()))?,
            );
            let data = fs::read(&exports)?;
            let previous_meshes = (self.report.meshes, self.report.scales);
            let result = package
                .prepare(&mut header, data, &mut self)
                .map_err(|e| format!("{}：{e}", file.display()))?;
            if let Some(new) = result {
                cancel.check()?;
                if (self.report.meshes, self.report.scales) != previous_meshes {
                    self.report.checks.track(file, &header, &exports)?;
                }
                fs::write(exports, new)?;
                fs::write(asset, header)?;
            } else {
                self.report.unchanged += 1;
            }
        }
        Ok(self.report)
    }
}

fn load(path: &Path) -> BuildOutcome<Schema> {
    let data = fs::read(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    Ok(Schema::parse(&data).map_err(|e| format!("{}：{e}", path.display()))?)
}

pub(super) fn apply(
    paths: &SpMaps,
    staging: &Path,
    cancel: &Cancellation,
    progress: Progress<'_>,
) -> BuildOutcome<MeshChecks> {
    progress.info(PrePackFix, 25, "加载 UE 5.4 → Silver Palace 属性映射");
    let from = load(&paths.vanilla)?;
    cancel.check()?;
    let to = load(&paths.silver_palace)?;
    progress.info(
        PrePackFix,
        26,
        format!(
            "扫描暂存资源，已加载枚举 {} → {}",
            from.enums.len(),
            to.enums.len()
        ),
    );
    let report = Remapper::new(&from, &to).run(staging, cancel)?;
    for message in report.warnings {
        progress.emit(PrePackFix, 27, Level::Warning, message);
    }
    for (prop, count) in report.dropped {
        progress.emit(
            PrePackFix,
            27,
            Level::Warning,
            format!("目标映射缺少 {prop}，已移除 {count} 个属性值"),
        );
    }
    progress.info(
        PrePackFix,
        28,
        format!(
            "扫描 {} 个包，重映射 {} 个导出，补全 {} 个骨骼网格的渲染资源，修正 {} 个网格的 100 倍根骨缩放，修复 {} 个身体顶点的描边法线，跳过 {} 个带标签包、{} 个未变化包",
            report.scanned, report.exports, report.meshes, report.scales, report.outline_vertices, report.tagged, report.unchanged
        ),
    );
    Ok(report.checks)
}

#[cfg(test)]
mod tests;
