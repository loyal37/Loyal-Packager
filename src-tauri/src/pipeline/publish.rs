use super::{copy_stream, runner::Cancellation};
use crate::models::{BuildOutcome, BuildStage, Progress};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use uuid::Uuid;

struct Entry {
    temporary: PathBuf,
    final_path: PathBuf,
    backup: PathBuf,
    backed_up: bool,
    published: bool,
}

// None is the reference CLI's replace policy. The desktop passes the names approved
// by the overwrite dialog, including an empty slice for a fresh output.
pub fn publish_with_rollback(
    sources: &[PathBuf; 3],
    output: &Path,
    approved: Option<&[String]>,
    cancel: &Cancellation,
    progress: Progress<'_>,
) -> BuildOutcome<[PathBuf; 3]> {
    fs::create_dir_all(output)?;
    let token = Uuid::new_v4().simple().to_string();
    let mut staged = Vec::new();
    let mut buffer = vec![0; 1024 * 1024];
    let transaction = (|| -> BuildOutcome<()> {
        for (i, source) in sources.iter().enumerate() {
            cancel.check()?;
            let leaf = source
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("无效的容器文件名。")?;
            let item = Entry {
                temporary: output.join(format!("{leaf}.{token}.tmp")),
                final_path: output.join(leaf),
                backup: output.join(format!("{leaf}.{token}.backup")),
                backed_up: false,
                published: false,
            };
            let mut input = File::open(source)?;
            let mut dest = File::create_new(&item.temporary)?;
            staged.push(item);
            copy_stream(&mut input, &mut dest, &mut buffer, cancel, |_| {})?;
            dest.sync_all()?;
            progress.info(
                BuildStage::Publishing,
                93 + i as u8 * 2,
                format!("暂存 {leaf}"),
            );
        }
        for item in &mut staged {
            cancel.check()?;
            if item.final_path.is_file() {
                let leaf = item.final_path.file_name().unwrap().to_string_lossy();
                if approved.is_some_and(|names| !names.iter().any(|name| name == leaf.as_ref())) {
                    return Err(format!("输出文件 {leaf} 已出现，请重新确认覆盖。").into());
                }
                fs::rename(&item.final_path, &item.backup)
                    .map_err(|e| format!("无法备份 {}：{e}", item.final_path.display()))?;
                item.backed_up = true;
            }
        }
        for item in &mut staged {
            cancel.check()?;
            // persist_noclobber also protects a file created between backup and promotion.
            tempfile::TempPath::try_from_path(&item.temporary)?
                .persist_noclobber(&item.final_path)
                .map_err(|e| format!("无法发布 {}：{}", item.final_path.display(), e.error))?;
            item.published = true;
            progress.info(
                BuildStage::Publishing,
                98,
                format!(
                    "发布 {}",
                    item.final_path.file_name().unwrap().to_string_lossy()
                ),
            );
        }
        cancel.check()
    })();

    let mut rollback_errors = Vec::new();
    if transaction.is_err() {
        for item in staged.iter().rev().filter(|i| i.published) {
            if let Err(e) = fs::remove_file(&item.final_path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    rollback_errors.push(e.to_string());
                }
            }
        }
        for item in staged.iter_mut().rev().filter(|i| i.backed_up) {
            match fs::rename(&item.backup, &item.final_path) {
                Ok(()) => item.backed_up = false,
                Err(e) => rollback_errors.push(format!("{}：{e}", item.backup.display())),
            }
        }
    }
    for item in &staged {
        let _ = fs::remove_file(&item.temporary);
        if item.backed_up && rollback_errors.is_empty() {
            let _ = fs::remove_file(&item.backup);
        }
    }
    if !rollback_errors.is_empty() {
        return Err(format!(
            "{} 自动回滚未能完整恢复。旧文件备份已保留。{}",
            transaction.unwrap_err(),
            rollback_errors.join(" / ")
        )
        .into());
    }
    transaction?;
    Ok(std::array::from_fn(|i| staged[i].final_path.clone()))
}

#[cfg(test)]
mod tests {
    use super::super::EXTENSIONS;
    use super::*;
    use crate::models::BuildError;

    fn fixture() -> (tempfile::TempDir, PathBuf, [PathBuf; 3]) {
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("out");
        fs::create_dir(&output).unwrap();
        let sources = EXTENSIONS.map(|ext| {
            let leaf = format!("Mod.1_P.{ext}");
            let path = tmp.path().join(&leaf);
            fs::write(&path, format!("new {ext}")).unwrap();
            fs::write(output.join(&leaf), format!("old {ext}")).unwrap();
            path
        });
        (tmp, output, sources)
    }

    #[test]
    fn replaces_existing_and_creates_missing() {
        let (_tmp, out, sources) = fixture();
        fs::remove_file(out.join("Mod.1_P.pak")).unwrap();
        let finals = publish_with_rollback(
            &sources,
            &out,
            None,
            &Cancellation::default(),
            Progress(&|_| {}),
        )
        .unwrap();
        for (file, ext) in finals.iter().zip(EXTENSIONS) {
            assert_eq!(fs::read_to_string(file).unwrap(), format!("new {ext}"));
        }
        assert_eq!(fs::read_dir(out).unwrap().count(), 3);
    }

    #[test]
    fn failed_third_move_restores_both_originals() {
        let (_tmp, out, sources) = fixture();
        let obstacle = out.join("Mod.1_P.ucas");
        fs::remove_file(&obstacle).unwrap();
        fs::create_dir(&obstacle).unwrap();
        assert!(publish_with_rollback(
            &sources,
            &out,
            None,
            &Cancellation::default(),
            Progress(&|_| {})
        )
        .is_err());
        for ext in ["pak", "utoc"] {
            assert_eq!(
                fs::read_to_string(out.join(format!("Mod.1_P.{ext}"))).unwrap(),
                format!("old {ext}")
            );
        }
        assert!(obstacle.is_dir());
        assert_eq!(fs::read_dir(out).unwrap().count(), 3);
    }

    #[test]
    fn cancellation_after_first_promotion_rolls_back() {
        let (_tmp, out, sources) = fixture();
        let cancel = Cancellation::default();
        let result = publish_with_rollback(
            &sources,
            &out,
            None,
            &cancel,
            Progress(&|event| {
                if event.percent == 98 {
                    cancel.cancel();
                }
            }),
        );
        assert!(matches!(result, Err(BuildError::Cancelled)));
        for ext in EXTENSIONS {
            assert_eq!(
                fs::read_to_string(out.join(format!("Mod.1_P.{ext}"))).unwrap(),
                format!("old {ext}")
            );
        }
        assert_eq!(fs::read_dir(out).unwrap().count(), 3);
    }

    #[test]
    fn unapproved_overwrite_rolls_back_backups() {
        let (_tmp, out, sources) = fixture();
        let allowed = ["Mod.1_P.pak".into()];
        assert!(publish_with_rollback(
            &sources,
            &out,
            Some(&allowed),
            &Cancellation::default(),
            Progress(&|_| {})
        )
        .is_err());
        for ext in EXTENSIONS {
            assert_eq!(
                fs::read_to_string(out.join(format!("Mod.1_P.{ext}"))).unwrap(),
                format!("old {ext}")
            );
        }
        assert_eq!(fs::read_dir(out).unwrap().count(), 3);
    }

    #[test]
    fn keeps_the_unrestored_backup_if_a_final_is_blocked() {
        let (_tmp, out, sources) = fixture();
        let cancel = Cancellation::default();
        let final_pak = out.join("Mod.1_P.pak");
        let result = publish_with_rollback(
            &sources,
            &out,
            None,
            &cancel,
            Progress(&|event| {
                if event.percent == 98 {
                    fs::remove_file(&final_pak).unwrap();
                    fs::create_dir(&final_pak).unwrap();
                    cancel.cancel();
                }
            }),
        );
        assert!(result.unwrap_err().to_string().contains("备份已保留"));
        let backups: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "backup"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(&backups[0]).unwrap(), "old pak");
        assert_eq!(fs::read_dir(out).unwrap().count(), 4);
    }
}
