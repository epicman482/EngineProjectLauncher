use crate::model::*;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

const LIBRARY: &str = "epl-library.json";
const SETTINGS: &str = "settings.json";
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub is_dark_mode: bool,
    pub custom_cache_location: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            is_dark_mode: true,
            custom_cache_location: String::new(),
        }
    }
}
impl Settings {
    fn cache(&self, dir: &Path) -> PathBuf {
        if self.custom_cache_location.trim().is_empty() {
            dir.to_owned()
        } else {
            PathBuf::from(&self.custom_cache_location)
        }
    }
}
pub struct Store {
    home: PathBuf,
    pub settings: Settings,
    pub first_run: bool,
    _lock: File,
}
fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    let bytes = fs::read(p).with_context(|| format!("Could not read {}", p.display()))?;
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
        .with_context(|| format!("Invalid JSON in {}", p.display()))
}
fn optional<T: DeserializeOwned + Default>(p: &Path) -> Result<T> {
    if p.try_exists()? {
        read(p)
    } else {
        Ok(T::default())
    }
}
fn write(p: &Path, v: &impl Serialize) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(p.parent().context("Missing destination")?)?;
    let data = serde_json::to_vec(v)?;
    tmp.write_all(&data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(p)
        .with_context(|| format!("Could not save {}", p.display()))?;
    Ok(())
}
pub fn legacy(path: &Path) -> Result<Catalog> {
    let mut lib = Catalog::default();
    let dir = if path.join("master_projects.json").try_exists()?
        || path.join("custom_plugins.json").try_exists()?
        || path.join("master_engines.json").try_exists()?
    {
        path.to_owned()
    } else {
        optional::<Settings>(&path.join(SETTINGS))?.cache(path)
    };
    if dir.join(LIBRARY).try_exists()? {
        lib.import(read(&dir.join(LIBRARY))?)?;
    } else {
        ensure!(
            dir.join("master_projects.json").try_exists()?
                || dir.join("master_engines.json").try_exists()?
                || dir.join("custom_plugins.json").try_exists()?,
            "No launcher cache found in {}",
            dir.display()
        );
        lib.import(Catalog {
            projects: optional(&dir.join("master_projects.json"))?,
            engines: optional(&dir.join("master_engines.json"))?,
            plugins: optional(&dir.join("custom_plugins.json"))?,
        })?;
    }
    Ok(lib)
}
impl Store {
    pub fn open(local: &Path) -> Result<(Self, Catalog, Option<String>)> {
        let home = local.join("EngineProjectLauncherRust");
        let old = local.join("EngineProjectLauncher");
        fs::create_dir_all(&home)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(home.join("app.lock"))?;
        lock.try_lock()
            .context("The Rust launcher is already running or its data folder is locked.")?;
        let mut s = Store {
            settings: optional(&home.join(SETTINGS))?,
            first_run: false,
            home,
            _lock: lock,
        };
        let mut notice = None;
        let path = s.dir().join(LIBRARY);
        let mut lib = if path.try_exists()? {
            read::<Catalog>(&path)?
        } else {
            ensure!(
                s.settings.custom_cache_location.is_empty(),
                "Library unavailable at {}. Reconnect the drive to avoid overwriting it.",
                path.display()
            );
            let mut lib = Catalog::default();
            if old.is_dir() {
                let imported = (|| -> Result<_> {
                    let prev: Settings = optional(&old.join(SETTINGS))?;
                    s.settings.is_dark_mode = prev.is_dark_mode;
                    let dir = prev.cache(&old);
                    legacy(&dir)
                })();
                notice = Some(match imported {
                    Ok(saved) => {
                        lib = saved;
                        format!(
                            "Imported {} projects and {} engines from the original launcher.",
                            lib.projects.len(),
                            lib.engines.len()
                        )
                    }
                    Err(e) => format!(
                        "Could not import the previous library. {e:#} Use Settings to import a folder."
                    ),
                });
            }
            // A saved empty library still belongs to a returning user.
            s.first_run = !s.home.join(SETTINGS).try_exists()? && notice.is_none();
            s.save(&lib)?;
            s.save_settings()?;
            lib
        };
        lib.relink();
        Ok((s, lib, notice))
    }
    pub fn dir(&self) -> PathBuf {
        self.settings.cache(&self.home)
    }
    pub fn save(&self, lib: &Catalog) -> Result<()> {
        write(&self.dir().join(LIBRARY), lib)
    }
    pub fn save_settings(&self) -> Result<()> {
        write(&self.home.join(SETTINGS), &self.settings)
    }
    pub fn relocate(&mut self, folder: &Path, lib: &Catalog) -> Result<()> {
        let previous = self.dir();
        if fs::canonicalize(folder)? == fs::canonicalize(&previous)? {
            return Ok(());
        }
        let dest = folder.join(LIBRARY);
        ensure!(
            !dest.try_exists()?,
            "That folder already contains a Rust library. Choose an empty folder or use Import."
        );
        ensure!(
            !folder.join("master_projects.json").try_exists()?
                && !folder.join("custom_plugins.json").try_exists()?
                && !folder.join("master_engines.json").try_exists()?,
            "Choose a folder separate from the original launcher cache."
        );
        write(&dest, lib)?;
        let old = std::mem::replace(&mut self.settings.custom_cache_location, text(folder));
        if let Err(e) = self.save_settings() {
            self.settings.custom_cache_location = old;
            return Err(e);
        }
        // Only remove the old Rust-owned file once both writes have succeeded.
        fs::remove_file(previous.join(LIBRARY))
            .context("Library moved, but the previous copy could not be removed.")?;
        Ok(())
    }
}
