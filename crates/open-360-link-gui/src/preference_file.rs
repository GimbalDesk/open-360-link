use std::{fs, io, path::Path};

use serde::{de::DeserializeOwned, Serialize};

use crate::state::PersistedAppSettings;

/// Desktop preferences are available even when no camera is connected.
pub(crate) trait LocalPreference: Default + DeserializeOwned + Serialize {
    const FILE_NAME: &'static str;

    fn load() -> Self {
        Self::load_from(&PersistedAppSettings::config_path().with_file_name(Self::FILE_NAME))
    }

    fn save(&self) -> io::Result<()> {
        self.save_to(&PersistedAppSettings::config_path().with_file_name(Self::FILE_NAME))
    }

    fn load_from(path: &Path) -> Self {
        match fs::read(path).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?)) {
            Ok(value) => value,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, preference = Self::FILE_NAME, "Could not read preference");
                }
                Self::default()
            }
        }
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let directory = path.parent().expect("preference has a config directory");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}
