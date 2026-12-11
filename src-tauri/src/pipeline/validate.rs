use super::{runner::Cancellation, EXTENSIONS};
use crate::{
    games::profile,
    models::{BuildOptions, BuildOutcome, GameId, ScanReport},
};
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

pub fn validate_name(name: &str) -> BuildOutcome<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("请输入模组名称。".into());
    }
    if matches!(trimmed, "." | "..") || trimmed.ends_with('.') || name.ends_with(' ') {
        return Err("模组名称不能以点或空格结尾。".into());
    }
    if name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return Err("模组名称包含 Windows 文件名不允许的字符。".into());
    }
    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    {
        return Err(format!("模组名称不能使用 Windows 保留名称“{stem}”。").into());
    }
    if trimmed
        .rsplit_once('.')
        .is_some_and(|(_, e)| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
    {
        return Err("只需输入模组名称，不要包含 .pak、.utoc 或 .ucas 扩展名。".into());
    }
    Ok(())
}

// Resolve junctions in the existing prefix even when the destination does not exist yet.
pub(crate) fn resolved_path(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut normalized = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(part.as_os_str()),
        }
    }
    // An account can traverse an ancestor without permission to open that
    // ancestor itself. Start at the requested directory, walking up only if absent.
    for ancestor in normalized.ancestors() {
        match fs::canonicalize(ancestor) {
            Ok(real) => return Ok(real.join(normalized.strip_prefix(ancestor).unwrap())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

pub fn validate(options: &BuildOptions) -> BuildOutcome<()> {
    let source = Path::new(&options.source_dir);
    if options.source_dir.trim().is_empty() || !source.is_dir() {
        return Err("请选择有效的模组资源目录。".into());
    }
    if options.output_dir.trim().is_empty() {
        return Err("请选择三件套输出目录。".into());
    }
    validate_name(&options.mod_name)?;
    let source = resolved_path(source)?;
    let output = resolved_path(Path::new(&options.output_dir))?;
    let mut output_parts = output.components();
    if source.components().all(|part| {
        output_parts.next().is_some_and(|candidate| {
            candidate.as_os_str().to_string_lossy().to_lowercase()
                == part.as_os_str().to_string_lossy().to_lowercase()
        })
    }) {
        return Err("输出目录不能放在资源目录内部，否则旧输出可能被再次打包。".into());
    }
    Ok(())
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) struct Manifest {
    pub files: Vec<PathBuf>,
    pub report: ScanReport,
}

pub(crate) fn manifest(root: &Path, game: GameId, cancel: &Cancellation) -> BuildOutcome<Manifest> {
    let root_meta =
        fs::symlink_metadata(root).map_err(|e| format!("无法扫描 {}：{e}", root.display()))?;
    if !root_meta.is_dir() || is_link(&root_meta) {
        return Err("请选择普通文件夹作为资源目录。".into());
    }
    let mut stack = vec![PathBuf::new()];
    let mut files = Vec::new();
    let mut assets = Vec::new();
    let mut exports = HashSet::new();
    let mut report = ScanReport::default();
    let expected = profile(game).expected_root;
    while let Some(dir) = stack.pop() {
        cancel.check()?;
        let path = root.join(&dir);
        for entry in fs::read_dir(&path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?
        {
            cancel.check()?;
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if is_link(&metadata) {
                continue;
            }
            let relative = dir.join(entry.file_name());
            if metadata.is_dir() {
                let is_content = entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("Content");
                report.has_content |= is_content;
                if is_content {
                    report.has_game_root |= relative
                        .to_string_lossy()
                        .replace('\\', "/")
                        .eq_ignore_ascii_case(expected);
                }
                stack.push(relative);
            } else if metadata.is_file() {
                report.total_bytes += metadata.len();
                match relative
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "uasset" => {
                        assets.push(
                            relative
                                .with_extension("uexp")
                                .to_string_lossy()
                                .to_lowercase(),
                        );
                    }
                    "uexp" => {
                        report.uexp_count += 1;
                        exports.insert(relative.to_string_lossy().to_lowercase());
                    }
                    "ubulk" => report.ubulk_count += 1,
                    _ => {}
                }
                files.push(relative);
            }
        }
    }
    report.file_count = files.len();
    report.uasset_count = assets.len();
    report.orphan_uasset_count = assets.iter().filter(|p| !exports.contains(*p)).count();
    if !report.has_content {
        report.warnings.push("未发现 Content 目录".into());
    }
    if !report.has_game_root {
        report.warnings.push(format!("预期资源根目录为 {expected}"));
        if let Ok(abs) = std::path::absolute(root) {
            for ancestor in abs.ancestors().skip(1).take(6) {
                if ancestor.join(expected).is_dir() {
                    report.suggested_root = Some(ancestor.to_path_buf());
                    break;
                }
            }
        }
    }
    if assets.is_empty() {
        report.warnings.push("未找到 .uasset 文件".into());
    }
    if report.orphan_uasset_count > 0 {
        report.warnings.push(format!(
            "{} 个 .uasset 缺少同名 .uexp",
            report.orphan_uasset_count
        ));
    }
    Ok(Manifest { files, report })
}

pub fn scan_source_dir(root: &Path, game: GameId) -> BuildOutcome<ScanReport> {
    Ok(manifest(root, game, &Cancellation::default())?.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_names() {
        for value in [
            "",
            "   ",
            ".",
            "..",
            "my.",
            "my ",
            "my. ",
            "con",
            "pRn.any",
            "AUX",
            "NUL.a.b",
            "cloCK$",
            "COM1",
            "lpt9.extra",
            "a/b",
            "a\\b",
            "x:",
            "a*",
            "x?",
            "x|",
            "x<",
            "x>",
            "x\"",
            "a\u{1f}",
            "m.PaK",
            "m.UTOC",
            "m.uCaS",
        ] {
            assert!(validate_name(value).is_err(), "{value:?}");
        }
        for n in 1..=9 {
            assert!(validate_name(&format!("lPt{n}.test")).is_err());
            assert!(validate_name(&format!("CoM{n}")).is_err());
        }
        for value in [
            "elyms_P",
            "  mod",
            "COM0",
            "LPT10",
            "mod.CON",
            "CONtrast",
            "中文 1.0_P",
        ] {
            assert!(validate_name(value).is_ok(), "{value:?}");
        }
    }

    #[test]
    fn output_must_be_outside_source_including_missing_descendants() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("source");
        fs::create_dir(&src).unwrap();
        let mut opts = BuildOptions {
            game: GameId::Nte,
            source_dir: src.display().to_string(),
            output_dir: String::new(),
            mod_name: "m".into(),
            auto_number: false,
            verify_strict: true,
        };
        assert!(validate(&opts).is_err());
        for bad in [
            src.clone(),
            src.join("new/sub"),
            tmp.path().join("other/../source/out"),
        ] {
            opts.output_dir = bad.display().to_string();
            assert!(validate(&opts).is_err());
        }
        opts.output_dir = tmp.path().join("source-extra").display().to_string();
        assert!(validate(&opts).is_ok());
        opts.source_dir = " ".into();
        assert!(validate(&opts).is_err());
    }

    #[test]
    fn scan_counts_and_nonblocking_warnings() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("HT/Content");
        fs::create_dir_all(&content).unwrap();
        for name in ["a.UASSET", "A.uexp", "b.uasset", "b.ubulk", "notes"] {
            fs::write(content.join(name), b"12").unwrap();
        }
        let r = scan_source_dir(tmp.path(), GameId::Nte).unwrap();
        assert_eq!(
            (
                r.file_count,
                r.uasset_count,
                r.uexp_count,
                r.ubulk_count,
                r.total_bytes
            ),
            (5, 2, 1, 1, 10)
        );
        assert!(r.has_content && r.has_game_root);
        assert_eq!(r.orphan_uasset_count, 1);
        let sp = scan_source_dir(tmp.path(), GameId::SilverPalace).unwrap();
        assert!(!sp.has_game_root);
        assert_eq!(sp.warnings.len(), 2);
    }
}
