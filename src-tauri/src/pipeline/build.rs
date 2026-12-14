use super::{
    copy_stream,
    naming::resolve_output_name,
    publish::publish_with_rollback,
    runner::{self, Cancellation, TextEncoding},
    validate, EXTENSIONS,
};
use crate::{
    games::profile,
    models::{
        BuildError, BuildOptions, BuildOutcome, BuildResult, BuildStage, GameId, Level, Progress,
    },
    tools::ToolLocator,
};
use std::{
    collections::hash_map::DefaultHasher,
    env,
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

struct Workspace {
    base: PathBuf,
    root: PathBuf,
}

impl Workspace {
    fn create() -> BuildOutcome<Self> {
        let base = env::temp_dir().join("Loyal-Packager");
        fs::create_dir_all(&base)?;
        if validate::is_link(&fs::symlink_metadata(&base)?) {
            return Err("临时工作目录不能是重解析点。".into());
        }
        let base = base.canonicalize()?;
        let root = base.join(Uuid::new_v4().simple().to_string());
        fs::create_dir(&root)?;
        Ok(Self { base, root })
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let expected = env::temp_dir().join("Loyal-Packager");
        if expected.canonicalize().ok().as_ref() == Some(&self.base)
            && self
                .root
                .canonicalize()
                .ok()
                .as_deref()
                .and_then(Path::parent)
                == Some(self.base.as_path())
            && self.root.parent() == Some(self.base.as_path())
        {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

// Serialize the numbering decision and transaction across GUI/CLI processes.
fn lock_destination(path: &Path) -> BuildOutcome<File> {
    let mut hasher = DefaultHasher::new();
    validate::resolved_path(path)?
        .to_string_lossy()
        .to_lowercase()
        .hash(&mut hasher);
    let lock_path = env::temp_dir().join(format!("Loyal-Packager-{:016x}.lock", hasher.finish()));
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x04000000); // FILE_FLAG_DELETE_ON_CLOSE
    }
    let handle = options.open(lock_path)?;
    handle
        .try_lock()
        .map_err(|e| format!("无法锁定输出目录（可能有其他构建正在发布）：{e}"))?;
    Ok(handle)
}

pub fn build(
    options: &BuildOptions,
    tools: &ToolLocator,
    approved: Option<&[String]>,
    cancel: &Cancellation,
    progress: Progress<'_>,
) -> BuildOutcome<BuildResult> {
    let result = build_inner(options, tools, approved, cancel, progress);
    match &result {
        Ok(done) => progress.info(
            BuildStage::Completed,
            100,
            format!("已发布三件套，共 {} B。", done.total_bytes),
        ),
        Err(BuildError::Cancelled) => progress.info(BuildStage::Cancelled, 0, "构建已取消。"),
        Err(e) => progress.emit(BuildStage::Failed, 0, Level::Error, e.to_string()),
    }
    result
}

fn build_inner(
    options: &BuildOptions,
    locator: &ToolLocator,
    approved: Option<&[String]>,
    cancel: &Cancellation,
    progress: Progress<'_>,
) -> BuildOutcome<BuildResult> {
    use BuildStage::*;
    progress.info(Preparing, 1, "扫描可打包资源");
    cancel.check()?;
    validate::validate(options)?;
    let game = profile(options.game);
    let source = std::path::absolute(&options.source_dir)?;
    let output = std::path::absolute(&options.output_dir)?;
    let _lock = lock_destination(&output)?;
    let preview = resolve_output_name(&output, &options.mod_name, options.auto_number);
    if approved.is_some_and(|list| preview.existing.iter().any(|name| !list.contains(name))) {
        return Err("输出文件已存在，请重新确认覆盖。".into());
    }
    let manifest = validate::manifest(&source, options.game, cancel)?;
    if manifest.report.uasset_count == 0 {
        return Err("资源目录中没有找到 .uasset 文件。".into());
    }
    for warning in &manifest.report.warnings {
        progress.emit(Preparing, 2, Level::Warning, warning);
    }
    progress.info(
        Preparing,
        3,
        format!(
            "{} · {} · {}",
            game.display_name, game.engine_version, preview.name
        ),
    );
    let tools = locator.resolve(options.game)?;
    let work = Workspace::create()?;
    let staging = work.root.join("staging");
    let container = work.root.join("container");
    fs::create_dir(&staging)?;
    fs::create_dir(&container)?;
    progress.info(Copying, 8, format!("创建安全副本：{}", source.display()));
    let total = manifest.report.total_bytes;
    let mut copied = 0;
    let mut last_report = Instant::now();
    let mut buffer = vec![0; 1024 * 1024];
    for relative in &manifest.files {
        cancel.check()?;
        let from = source.join(relative);
        if validate::is_link(&fs::symlink_metadata(&from)?) {
            continue;
        }
        let to = staging.join(relative);
        fs::create_dir_all(to.parent().unwrap())?;
        let mut source_options = OpenOptions::new();
        source_options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            source_options.share_mode(1); // FILE_SHARE_READ, as in the reference staging copy.
        }
        let mut input = source_options
            .open(&from)
            .map_err(|e| format!("无法读取 {}：{e}", from.display()))?;
        let mut dest = File::create_new(to)?;
        copy_stream(&mut input, &mut dest, &mut buffer, cancel, |n| {
            copied += n;
            if last_report.elapsed() >= Duration::from_millis(120) {
                let fraction = (copied as f64 / total.max(1) as f64).min(1.0);
                progress.info(
                    Copying,
                    8 + (fraction * 16.).round() as u8,
                    format!("复制 {} · {:.0}%", relative.display(), fraction * 100.),
                );
                last_report = Instant::now();
            }
        })?;
    }
    progress.info(Copying, 24, format!("副本就绪，共 {copied} B"));
    let checks = game.hook.apply(&tools, &staging, cancel, progress)?;
    let files = EXTENSIONS.map(|ext| container.join(format!("{}.{ext}", preview.name)));
    let utoc = files[1].as_os_str();
    progress.info(
        Packaging,
        52,
        format!("retoc to-zen · {}", game.engine_version),
    );
    runner::run(
        &tools.retoc,
        &[
            "to-zen".as_ref(),
            staging.as_os_str(),
            utoc,
            "--version".as_ref(),
            game.engine_version.as_ref(),
            "--verbose".as_ref(),
        ],
        TextEncoding::Utf8,
        cancel,
        |line, _| {
            if !line.trim().is_empty() {
                progress.info(Packaging, 70, line);
            }
        },
    )?
    .ensure_success("IoStore 打包失败")?;

    let mut sizes = [0u64; 3];
    for (i, file) in files.iter().enumerate() {
        if !file.is_file() {
            return Err(format!("Retoc 未生成预期文件：{}", file.display()).into());
        }
        sizes[i] = fs::metadata(file)?.len();
    }
    progress.info(Verifying, 82, "运行 retoc verify");
    let verify = runner::run(
        &tools.retoc,
        &["verify".as_ref(), utoc],
        TextEncoding::Utf8,
        cancel,
        |line, _| {
            if !line.trim().is_empty() {
                progress.info(Verifying, 88, line);
            }
        },
    )?;
    if let Err(e) = verify.ensure_success("容器完整性验证失败") {
        if options.game == GameId::Nte || options.verify_strict {
            return Err(e);
        }
        progress.emit(
            Verifying,
            88,
            Level::Warning,
            format!("{e}。当前档案允许继续检查索引。"),
        );
    }
    let mut list_args = vec!["list".as_ref(), utoc];
    if !checks.is_empty() {
        list_args.push("--path".as_ref());
    }
    let list = runner::run(
        &tools.retoc,
        &list_args,
        TextEncoding::Utf8,
        cancel,
        |_, _| {},
    )?;
    list.ensure_success("容器索引读取失败")?;
    let count = list.stdout.iter().filter(|l| !l.trim().is_empty()).count();
    if count == 0 {
        return Err("容器索引为空，已停止发布。".into());
    }
    if !checks.is_empty() {
        let n = checks.verify(&tools.retoc, &files[1], &list.stdout, cancel)?;
        progress.info(
            Verifying,
            89,
            format!("已回读 {n} 个骨骼网格包，导出数据与资源表一致"),
        );
    }
    progress.info(
        Verifying,
        90,
        format!(
            "索引 {count} 个数据块 · PAK {} B / UTOC {} B / UCAS {} B",
            sizes[0], sizes[1], sizes[2]
        ),
    );
    progress.info(Publishing, 92, format!("输出目录：{}", output.display()));
    let [pak, utoc, ucas] = publish_with_rollback(&files, &output, approved, cancel, progress)?;
    Ok(BuildResult {
        output_dir: output,
        pak,
        utoc,
        ucas,
        total_bytes: sizes.iter().sum(),
        indexed_chunk_count: count,
        verified: verify.status.success(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_guard_removes_its_tree_and_leaves_unrelated_paths_alone() {
        let root = {
            let work = Workspace::create().unwrap();
            fs::create_dir(work.root.join("staging")).unwrap();
            fs::write(work.root.join("staging/asset"), b"data").unwrap();
            work.root.clone()
        };
        assert!(!root.exists());
        let other = tempfile::tempdir().unwrap();
        let keep = other.path().join("unrelated");
        fs::create_dir(&keep).unwrap();
        drop(Workspace {
            base: other.path().to_owned(),
            root: keep.clone(),
        });
        assert!(keep.is_dir());
    }
}
