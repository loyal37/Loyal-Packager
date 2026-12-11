use serde::{Deserialize, Serialize};
use std::{fmt, io, path::PathBuf, str::FromStr};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameId {
    #[default]
    Nte,
    SilverPalace,
}

impl FromStr for GameId {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "nte" => Ok(Self::Nte),
            "silver_palace" => Ok(Self::SilverPalace),
            _ => Err(format!("未知游戏 {value}，可选 nte / silver_palace。")),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BuildOptions {
    pub game: GameId,
    pub source_dir: String,
    pub output_dir: String,
    pub mod_name: String,
    pub auto_number: bool,
    pub verify_strict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum BuildStage {
    Preparing,
    Copying,
    PrePackFix,
    Packaging,
    Verifying,
    Publishing,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildProgress {
    pub stage: BuildStage,
    pub percent: u8,
    pub level: Level,
    pub line: String,
}

#[derive(Clone, Copy)]
pub struct Progress<'a>(pub &'a (dyn Fn(BuildProgress) + Sync));

impl Progress<'_> {
    pub fn emit(&self, stage: BuildStage, percent: u8, level: Level, line: impl Into<String>) {
        (self.0)(BuildProgress {
            stage,
            percent,
            level,
            line: line.into(),
        });
    }

    pub fn info(&self, stage: BuildStage, percent: u8, line: impl Into<String>) {
        self.emit(stage, percent, Level::Info, line);
    }
}

#[derive(Debug, Serialize)]
pub struct BuildResult {
    pub output_dir: PathBuf,
    pub pak: PathBuf,
    pub utoc: PathBuf,
    pub ucas: PathBuf,
    pub total_bytes: u64,
    pub indexed_chunk_count: usize,
    pub verified: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct ScanReport {
    pub file_count: usize,
    pub uasset_count: usize,
    pub uexp_count: usize,
    pub ubulk_count: usize,
    pub total_bytes: u64,
    pub has_content: bool,
    pub has_game_root: bool,
    pub orphan_uasset_count: usize,
    pub warnings: Vec<String>,
    pub suggested_root: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
pub struct OutputPreview {
    pub name: String,
    pub existing: Vec<String>,
}

#[derive(Debug)]
pub enum BuildError {
    Cancelled,
    Failure(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("构建已取消。"),
            Self::Failure(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for BuildError {}
impl From<io::Error> for BuildError {
    fn from(value: io::Error) -> Self {
        Self::Failure(value.to_string())
    }
}
impl From<String> for BuildError {
    fn from(value: String) -> Self {
        Self::Failure(value)
    }
}
impl From<&str> for BuildError {
    fn from(value: &str) -> Self {
        Self::Failure(value.into())
    }
}
pub type BuildOutcome<T> = Result<T, BuildError>;
