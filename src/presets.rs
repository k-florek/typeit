//! The user's own Type Settings presets, kept in one file for all documents.
use crate::doc::TypeSettings;
use crate::export::write_file;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::PathBuf;

pub const LONGEST_NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub settings: TypeSettings,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    presets: Vec<Preset>,
}

pub struct Presets {
    path: Option<PathBuf>,
    list: Vec<Preset>,
}

impl Presets {
    /// Reads the presets, also returning a message if that failed.
    pub fn open(path: Option<PathBuf>) -> (Self, Option<String>) {
        let mut presets = Self { path, list: Vec::new() };
        let problem = presets.reload().err();
        (presets, problem)
    }

    /// Where presets live for this user, by each system's convention.
    pub fn default_path() -> Option<PathBuf> {
        let folder = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let base = if cfg!(target_os = "windows") {
            folder("APPDATA")
        } else if cfg!(target_os = "macos") {
            folder("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config")))
        };
        base.map(|base| base.join("typeit").join("presets.json"))
    }

    pub fn list(&self) -> &[Preset] {
        &self.list
    }

    pub fn contains(&self, name: &str) -> bool {
        self.list.iter().any(|p| p.name == name)
    }

    /// Adds a preset, or replaces the one with that name.
    pub fn save(&mut self, name: &str, settings: TypeSettings) -> Result<(), String> {
        self.change(|list| match list.iter_mut().find(|p| p.name == name) {
            Some(preset) => preset.settings = settings,
            None => list.push(Preset { name: name.to_owned(), settings }),
        })
    }

    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        self.change(|list| list.retain(|p| p.name != name))
    }

    /// Starts from the file as it is now, since another window may have
    /// changed it, and keeps the change only if it reaches the disk.
    fn change(&mut self, edit: impl FnOnce(&mut Vec<Preset>)) -> Result<(), String> {
        self.reload()?;
        let path = self.path.as_ref().ok_or("There is no folder to keep presets in.")?;
        let mut presets = self.list.clone();
        edit(&mut presets);
        let file = File { presets };
        let json = serde_json::to_string_pretty(&file).expect("presets are always representable");
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| write_file(path, json.as_bytes()))
            .map_err(|error| format!("Could not save presets to {}: {error}", path.display()))?;
        self.list = file.presets;
        Ok(())
    }

    /// An unreadable file is reported and never overwritten.
    fn reload(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        let problem =
            |error: String| format!("Could not read your presets in {}: {error}", path.display());
        let mut file: File = match std::fs::read_to_string(path) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| problem(e.to_string()))?,
            Err(error) if error.kind() == ErrorKind::NotFound => File::default(),
            Err(error) => return Err(problem(error.to_string())),
        };
        file.presets.iter_mut().for_each(|p| p.settings.sanitize());
        self.list = file.presets;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_survive_reopening_and_share_one_file() {
        let folder = std::env::temp_dir().join(format!("typeit-presets-{}", std::process::id()));
        let path = folder.join("nested").join("presets.json");
        let (mut one, problem) = Presets::open(Some(path.clone()));
        assert!(problem.is_none() && one.list().is_empty());
        let (mut two, _) = Presets::open(Some(path.clone()));
        one.save("Mill office", TypeSettings::HEAVY).unwrap();
        two.save("Caf\u{e9} \"No. 2\"", TypeSettings::LIGHT).unwrap();
        two.save("Mill office", TypeSettings::clean()).unwrap();

        let (mut again, _) = Presets::open(Some(path.clone()));
        assert_eq!(again.list().len(), 2);
        assert_eq!(again.list()[0].settings, TypeSettings::clean());
        again.delete("Mill office").unwrap();
        assert!(!again.contains("Mill office") && again.list().len() == 1);

        std::fs::write(&path, "damaged").unwrap();
        let (mut broken, problem) = Presets::open(Some(path.clone()));
        assert!(problem.is_some());
        assert!(broken.save("New", TypeSettings::LIGHT).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "damaged");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
