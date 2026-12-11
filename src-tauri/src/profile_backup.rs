//! Portable profile data. Machine settings such as portal tokens stay local.
use crate::hidpp::{Error, Result};
use crate::profiles::{Config, Profile};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileBackup {
    open_ghub_profile_version: u32,
    profiles: Vec<Profile>,
    active_profile: String,
    persistent_profile: String,
    active_profile_per_app: HashMap<String, String>,
    locks: HashMap<String, Vec<String>>,
}

impl ProfileBackup {
    pub fn from_config(config: &Config) -> Self {
        let mut backup = Self {
            open_ghub_profile_version: 1,
            profiles: config.profiles.clone(),
            active_profile: config.active_profile.clone(),
            persistent_profile: config.settings.persistent_profile.clone(),
            active_profile_per_app: config.settings.active_profile_per_app.clone(),
            locks: config.settings.locks.clone(),
        };
        // Older versions could leave stale references after deleting a profile.
        if !backup
            .profiles
            .iter()
            .any(|p| p.id == backup.persistent_profile)
        {
            backup.persistent_profile = "default".into();
        }
        backup.active_profile_per_app.retain(|app, id| {
            backup
                .profiles
                .iter()
                .any(|p| p.id == *id && p.application_id.as_ref() == Some(app))
        });
        backup
    }

    pub fn parse(text: &str) -> Result<Self> {
        let backup: Self =
            serde_json::from_str(text).map_err(|_| Error::other("Invalid profile backup."))?;
        if backup.open_ghub_profile_version != 1 {
            return Err(Error::other("Unsupported profile backup version."));
        }
        backup.validate()?;
        Ok(backup)
    }

    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        for p in &self.profiles {
            if p.id.trim().is_empty() || p.name.trim().is_empty() || !ids.insert(p.id.as_str()) {
                return Err(Error::other("Invalid profile backup."));
            }
        }
        if !ids.contains("default")
            || !ids.contains(self.active_profile.as_str())
            || !ids.contains(self.persistent_profile.as_str())
            || self.active_profile_per_app.iter().any(|(app, id)| {
                !self
                    .profiles
                    .iter()
                    .any(|p| &p.id == id && p.application_id.as_ref() == Some(app))
            })
        {
            return Err(Error::other("Invalid profile backup."));
        }
        Ok(())
    }

    pub fn summary(&self) -> (usize, usize) {
        let scripts = self
            .profiles
            .iter()
            .filter(|p| p.script.as_deref().is_some_and(|s| !s.trim().is_empty()))
            .count();
        (self.profiles.len(), scripts)
    }

    pub fn apply(self, config: &mut Config) {
        config.profiles = self.profiles;
        config.active_profile = self.active_profile;
        config.settings.persistent_profile = self.persistent_profile;
        config.settings.active_profile_per_app = self.active_profile_per_app;
        config.settings.locks = self.locks;
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let dir = path
            .parent()
            .ok_or_else(|| Error::other("Invalid backup path."))?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(io_error)?;
        serde_json::to_writer_pretty(&mut file, self).map_err(|e| Error::other(e.to_string()))?;
        file.flush().map_err(io_error)?;
        file.as_file().sync_all().map_err(io_error)?;
        file.persist(path).map_err(|e| io_error(e.error))?;
        Ok(())
    }
}

fn io_error(e: std::io::Error) -> Error {
    Error::other(format!("Could not save profile backup: {e}"))
}
