use crate::{model::*, platform};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Scan {
    pub roots: Vec<PathBuf>,
    pub target: Option<String>,
    pub engines: bool,
    pub plugins: Vec<Plugin>,
}
#[derive(Default)]
pub struct Batch {
    pub found: Catalog,
    pub dirs: usize,
    pub skipped: usize,
    protected: HashSet<String>,
}
pub struct Worker<T> {
    cancel: Arc<AtomicBool>,
    pub rx: Receiver<Result<T>>,
    pub status: Receiver<String>,
}
impl<T> Worker<T> {
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}
impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        self.stop()
    }
}
pub fn worker<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce(&AtomicBool, &mut dyn FnMut(String)) -> Result<T> + Send + 'static,
) -> Worker<T> {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    let (messages, status) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        let result = job(&flag, &mut |msg| {
            let _ = messages.send(msg);
            ctx.request_repaint()
        });
        let _ = tx.send(result);
        ctx.request_repaint();
    });
    Worker { cancel, rx, status }
}
fn skip(name: &str) -> bool {
    matches!(
        name,
        "templates"
            | "featurepacks"
            | "engine"
            | "library"
            | "packagecache"
            | ".git"
            | "intermediate"
            | "saved"
            | "deriveddatacache"
            | "node_modules"
            | "$recycle.bin"
            | "system volume information"
            | "windows.old"
            | ".vs"
    )
}
pub fn reparse(m: &fs::Metadata) -> bool {
    m.file_attributes() & 0x400 != 0
}
fn small(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut content = String::new();
    fs::File::open(path)
        .ok()?
        .take(4 * 1024 * 1024)
        .read_to_string(&mut content)
        .ok()?;
    Some(content.trim_start_matches('\u{feff}').into())
}
fn json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&small(path)?).ok()
}
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn project(path: &Path, root: &Path, id: &str, version: &str) -> Item {
    let meta = fs::metadata(path).ok();
    let project_name = if id == UNITY {
        name(path)
    } else {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    Item {
        name: project_name,
        full_path: text(path),
        root_path: text(root),
        version: version.into(),
        owning_plugin_id: id.into(),
        engine_version: match id {
            UE => format!("Unreal {version}"),
            UNITY => format!("Unity {version}"),
            _ => "Custom".into(),
        },
        raw_date_created: meta
            .as_ref()
            .and_then(|m| m.created().ok())
            .map(stamp)
            .unwrap_or_default(),
        raw_last_opened: meta
            .as_ref()
            .and_then(|m| m.accessed().ok())
            .map(stamp)
            .unwrap_or_default(),
        ..Default::default()
    }
}
fn editor(root: &Path, id: &str, name: String, version: String) -> Item {
    Item {
        engine_version: name.clone(),
        name,
        full_path: text(root),
        root_path: text(root),
        owning_plugin_id: id.into(),
        version,
        ..Default::default()
    }
}
fn unreal_install(dir: &Path, aliases: &HashMap<String, String>) -> Option<Item> {
    let bin = dir.join("Engine/Binaries/Win64");
    let ue5 = bin.join("UnrealEditor.exe").is_file();
    if !ue5 && !bin.join("UE4Editor.exe").is_file() {
        return None;
    }
    let folder = name(dir);
    let mut version = folder.trim_start_matches("UE_").to_string();
    let mut versions = Vec::new();
    if let Some(b) = json(&dir.join("Engine/Build/Build.version"))
        && let (Some(major), Some(minor)) = (b["MajorVersion"].as_u64(), b["MinorVersion"].as_u64())
    {
        version = format!("{major}.{minor}");
        if let Some(patch) = b["PatchVersion"].as_u64() {
            versions.push(format!("{version}.{patch}"));
        }
    }
    if let Some(id) = aliases.get(&key(&text(dir))) {
        versions.push(id.clone());
    }
    let mut e = editor(dir, UE, format!("Unreal Engine {version}"), version);
    e.aliases = versions;
    e.display_thumbnail = if ue5 {
        "/Images/UE5.png"
    } else {
        "/Images/UE4.jpg"
    }
    .into();
    Some(e)
}
impl Scan {
    pub fn includes(&self, id: &str) -> bool {
        self.target.as_deref().is_none_or(|v| v == id)
    }
    pub fn run(&self, cancel: &AtomicBool, report: &mut dyn FnMut(String)) -> Result<Batch> {
        // Keep work on the same volume sequential. At most four volumes are read at once.
        let mut volumes = std::collections::BTreeMap::<String, Vec<PathBuf>>::new();
        for dir in &self.roots {
            let volume = dir.ancestors().last().context("Missing volume")?;
            volumes
                .entry(key(&text(volume)))
                .or_default()
                .push(dir.clone());
        }
        if volumes.len() <= 1 {
            return self.volume(cancel, report);
        }
        let volumes: Vec<_> = volumes.into_values().collect();
        let mut combined = Batch::default();
        for chunk in volumes.chunks(4) {
            ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
            std::thread::scope(|scope| -> Result<()> {
                let (tx, rx) = mpsc::channel();
                let mut handles = vec![];
                for roots in chunk {
                    let mut job = self.clone();
                    job.roots = roots.clone();
                    let tx = tx.clone();
                    handles.push(scope.spawn(move || {
                        job.volume(cancel, &mut |msg| {
                            let _ = tx.send(msg);
                        })
                    }));
                }
                drop(tx);
                for msg in rx {
                    report(msg)
                }
                for handle in handles {
                    let b = handle
                        .join()
                        .map_err(|_| anyhow::anyhow!("A drive scan failed."))??;
                    combined.dirs += b.dirs;
                    combined.skipped += b.skipped;
                    combined.protected.extend(b.protected);
                    combined.found.projects.extend(b.found.projects);
                    combined.found.engines.extend(b.found.engines);
                }
                Ok(())
            })?;
        }
        Ok(combined)
    }
    fn volume(&self, cancel: &AtomicBool, report: &mut dyn FnMut(String)) -> Result<Batch> {
        ensure!(
            !self.roots.is_empty(),
            "Select at least one drive or directory."
        );
        let mut result = Batch::default();
        let ue = self.includes(UE);
        let unity = self.includes(UNITY);
        let aliases = if ue && self.engines {
            platform::unreal_builds()
        } else {
            HashMap::new()
        };
        let mut extensions: HashMap<String, Vec<&Plugin>> = HashMap::new();
        let mut executables: HashMap<String, Vec<&Plugin>> = HashMap::new();
        for p in self.plugins.iter().filter(|p| self.includes(&p.plugin_id)) {
            p.validate()
                .with_context(|| format!("Check the {} plugin settings", p.engine_name))?;
            extensions
                .entry(p.target_extension.trim_start_matches('.').to_lowercase())
                .or_default()
                .push(p);
            if p.can_scan_for_engines && self.engines {
                executables
                    .entry(p.target_engine_executable.to_lowercase())
                    .or_default()
                    .push(p);
            }
        }
        let mut last = Instant::now();
        let mut roots = self.roots.clone();
        roots.sort_by_key(|p| p.components().count());
        let mut done: Vec<PathBuf> = vec![];
        for root in roots {
            if done.iter().any(|d| inside(&text(&root), &text(d))) {
                continue;
            }
            ensure!(
                root.is_absolute() && !reparse(&root.symlink_metadata()?) && root.is_dir(),
                "Use a real local folder or drive as the scan root."
            );
            report(format!("Scanning {}", root.display()));
            let mut pending = vec![root.clone()];
            while let Some(dir) = pending.pop() {
                ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
                let entries = match fs::read_dir(&dir) {
                    Ok(d) => d,
                    Err(e) if dir == root => {
                        return Err(e).with_context(|| format!("Cannot read {}", dir.display()));
                    }
                    Err(_) => {
                        result.protect(&dir);
                        continue;
                    }
                };
                result.dirs += 1;
                for entry in entries {
                    ensure!(!cancel.load(Ordering::Relaxed), "Scan cancelled");
                    let Ok(entry) = entry else {
                        result.protect(&dir);
                        continue;
                    };
                    let Ok(meta) = entry.metadata() else {
                        result.protect(&dir);
                        continue;
                    };
                    if reparse(&meta) {
                        result.protect(&entry.path());
                        continue;
                    }
                    let filename = entry.file_name().to_string_lossy().to_lowercase();
                    if meta.is_dir() {
                        if ue
                            && self.engines
                            && filename == "engine"
                            && let Some(e) = unreal_install(&dir, &aliases)
                        {
                            result.found.engines.push(e)
                        }
                        if unity
                            && filename == "projectsettings"
                            && entry.path().join("ProjectVersion.txt").is_file()
                        {
                            let version = small(&entry.path().join("ProjectVersion.txt"))
                                .and_then(|s| {
                                    s.lines().find_map(|l| {
                                        l.trim()
                                            .strip_prefix("m_EditorVersion:")
                                            .map(|v| v.trim().to_owned())
                                    })
                                })
                                .unwrap_or_else(|| "Unknown".into());
                            result
                                .found
                                .projects
                                .push(project(&dir, &dir, UNITY, &version));
                        }
                        if unity
                            && self.engines
                            && filename == "editor"
                            && entry.path().join("Unity.exe").is_file()
                        {
                            result.found.engines.push(editor(
                                &dir,
                                UNITY,
                                format!("Unity {}", name(&dir)),
                                name(&dir),
                            ));
                        }
                        if !skip(&filename) {
                            pending.push(entry.path());
                        } else {
                            result.protected.insert(key(&text(&entry.path())));
                        }
                    } else if meta.is_file() {
                        if ue && filename.ends_with(".uproject") {
                            let version = json(&entry.path())
                                .and_then(|j| j["EngineAssociation"].as_str().map(String::from))
                                .filter(|v| !v.is_empty())
                                .unwrap_or_else(|| "Unknown".into());
                            result
                                .found
                                .projects
                                .push(project(&entry.path(), &dir, UE, &version));
                        }
                        if let Some((_, ext)) = filename.rsplit_once('.')
                            && let Some(plugins) = extensions.get(ext)
                        {
                            for p in plugins {
                                let mut item = project(&entry.path(), &dir, &p.plugin_id, "Custom");
                                item.display_thumbnail = p.thumbnail_path.clone();
                                item.engine_version = p.engine_name.clone();
                                result.found.projects.push(item)
                            }
                        }
                        if let Some(plugins) = executables.get(&filename) {
                            let version =
                                platform::file_version(&entry.path()).unwrap_or_else(|| name(&dir));
                            for p in plugins {
                                let mut item = editor(
                                    &dir,
                                    &p.plugin_id,
                                    format!("{} {version}", p.engine_name),
                                    version.clone(),
                                );
                                item.display_thumbnail = p.thumbnail_path.clone();
                                result.found.engines.push(item)
                            }
                        }
                    }
                }
                if last.elapsed() >= Duration::from_millis(120) {
                    report(format!(
                        "{} folders  ·  {} projects  ·  {} editors\n{}",
                        result.dirs,
                        result.found.projects.len(),
                        result.found.engines.len(),
                        dir.display()
                    ));
                    last = Instant::now();
                }
            }
            done.push(root)
        }
        Ok(result)
    }
    pub fn merge(&self, lib: &mut Catalog, batch: Batch) {
        for p in &self.plugins {
            if !lib
                .plugins
                .iter()
                .any(|existing| existing.plugin_id == p.plugin_id)
            {
                lib.plugins.push(p.clone());
            }
        }
        let roots: Vec<_> = self.roots.iter().map(|p| text(p)).collect();
        for (items, fresh, is_engine) in [
            (&mut lib.projects, batch.found.projects, false),
            (&mut lib.engines, batch.found.engines, true),
        ] {
            if is_engine && !self.engines {
                continue;
            }
            let mut old = HashMap::new();
            let mut next = Vec::with_capacity(items.len());
            for it in items.drain(..) {
                if self.includes(&it.owning_plugin_id)
                    && roots.iter().any(|r| inside(&it.full_path, r))
                {
                    old.insert(it.id(), it);
                } else {
                    next.push(it)
                }
            }
            let mut seen = HashSet::new();
            for mut it in fresh {
                let id = it.id();
                if let Some(prev) = old.remove(&id) {
                    it.preserve(&prev)
                }
                if seen.insert(id) {
                    next.push(it)
                }
            }
            for it in old.into_values() {
                if it
                    .path()
                    .ancestors()
                    .any(|p| batch.protected.contains(&key(&text(p))))
                {
                    next.push(it)
                }
            }
            *items = next
        }
        lib.relink()
    }
}
impl Batch {
    fn protect(&mut self, path: &Path) {
        self.skipped += 1;
        self.protected.insert(key(&text(path)));
    }
}
pub fn measure(root: &Path, cancel: &AtomicBool, report: &mut dyn FnMut(String)) -> Result<String> {
    let mut bytes = 0u64;
    let mut skipped = 0usize;
    let mut last = Instant::now();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(d) => d,
            Err(e) if dir == root => return Err(e.into()),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        for entry in entries {
            ensure!(!cancel.load(Ordering::Relaxed), "Cancelled");
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            if reparse(&meta) {
                skipped += 1;
                continue;
            }
            if meta.is_dir() {
                pending.push(entry.path())
            } else {
                bytes = bytes.saturating_add(meta.len())
            }
            if last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                report(format!("{} so far", size_label(bytes)));
            }
        }
    }
    let mut msg = size_label(bytes);
    if skipped > 0 {
        msg.push_str(&format!(" ({skipped} skipped)"))
    }
    Ok(msg)
}
