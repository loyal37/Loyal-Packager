use crate::{games::profile, models::GameId};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub source_dir: String,
    pub output_dir: String,
    pub mod_name: String,
    pub auto_number: bool,
    pub verify_strict: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            source_dir: String::new(),
            output_dir: String::new(),
            mod_name: "Mod_P".into(),
            auto_number: false,
            verify_strict: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub active_game: GameId,
    pub theme: Theme,
    pub games: HashMap<GameId, GameSettings>,
}

impl Default for Settings {
    fn default() -> Self {
        let games = [GameId::Nte, GameId::SilverPalace]
            .into_iter()
            .map(|id| {
                (
                    id,
                    GameSettings {
                        verify_strict: profile(id).default_strict,
                        ..GameSettings::default()
                    },
                )
            })
            .collect();
        Self {
            active_game: GameId::Nte,
            theme: Theme::Dark,
            games,
        }
    }
}

impl Settings {
    fn normalize(&mut self) {
        for (game, defaults) in Self::default().games {
            self.games.entry(game).or_insert(defaults);
        }
        self.games.get_mut(&GameId::Nte).unwrap().verify_strict = true;
    }
    pub fn load_from(path: &Path) -> io::Result<Self> {
        match fs::File::open(path) {
            Ok(file) => {
                let mut settings: Self = serde_json::from_reader(file)?;
                settings.normalize();
                Ok(settings)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

pub fn settings_path() -> io::Result<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Loyal Packager/settings.json"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到 LOCALAPPDATA 配置目录。"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_settings_and_independent_profiles_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        let fresh = Settings::load_from(&path).unwrap();
        assert_eq!(fresh.games.len(), 2);
        fs::write(&path, r#"{"active_game":"silver_palace","theme":"light","games":{"silver_palace":{"mod_name":"SP_P","verify_strict":false}}}"#).unwrap();
        let mut settings = Settings::load_from(&path).unwrap();
        assert_eq!(settings.games[&GameId::Nte].mod_name, "Mod_P");
        settings.games.get_mut(&GameId::Nte).unwrap().source_dir = "nte source".into();
        settings.save_to(&path).unwrap();
        let saved = Settings::load_from(&path).unwrap();
        assert_eq!(saved.active_game, GameId::SilverPalace);
        assert_eq!(saved.theme, Theme::Light);
        assert!(!saved.games[&GameId::SilverPalace].verify_strict);
        assert_eq!(saved.games[&GameId::SilverPalace].source_dir, "");
        assert_eq!(saved.games[&GameId::Nte].source_dir, "nte source");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
