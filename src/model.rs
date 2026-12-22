use anyhow::{Result, ensure};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub const UE: &str = "native_unreal";
pub const UNITY: &str = "native_unity";
pub fn key(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
pub fn inside(s: &str, root: &str) -> bool {
    let k = key(s);
    let base = key(root);
    !base.is_empty() && (k == base || k.strip_prefix(&base).is_some_and(|v| v.starts_with('\\')))
}
pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
pub fn stamp(time: SystemTime) -> String {
    DateTime::<Local>::from(time)
        .naive_local()
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string()
}
pub fn date(raw: &str) -> String {
    raw.get(..10)
        .filter(|s| !s.starts_with("0001"))
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .map(|d| d.format("%b %-d, %Y").to_string())
        .unwrap_or_else(|| "Unknown".into())
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Plugin {
    pub plugin_id: String,
    pub engine_name: String,
    pub target_extension: String,
    pub thumbnail_path: String,
    pub can_scan_for_engines: bool,
    pub target_engine_executable: String,
}
impl Plugin {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.engine_name.trim().is_empty() && self.engine_name.chars().count() <= 64,
            "Enter an engine name up to 64 characters."
        );
        let ext = self.target_extension.trim_start_matches('.');
        ensure!(
            !ext.is_empty()
                && ext
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_')),
            "Use a single file extension such as .blend"
        );
        ensure!(
            !matches!(
                ext.to_ascii_lowercase().as_str(),
                "exe"
                    | "com"
                    | "bat"
                    | "cmd"
                    | "ps1"
                    | "js"
                    | "vbs"
                    | "msi"
                    | "lnk"
                    | "url"
                    | "scr"
                    | "reg"
                    | "hta"
                    | "pif"
                    | "cpl"
                    | "wsf"
                    | "msc"
                    | "uproject"
            ),
            "Choose a project document extension."
        );
        if self.can_scan_for_engines {
            let exe = &self.target_engine_executable;
            ensure!(
                exe.len() > 4
                    && exe.to_ascii_lowercase().ends_with(".exe")
                    && !exe.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0']),
                "Enter an executable name such as blender.exe without a directory."
            );
        }
        Ok(())
    }
}
#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "PascalCase")]
pub struct Item {
    pub name: String,
    pub full_path: String,
    pub root_path: String,
    pub engine_version: String,
    pub display_thumbnail: String,
    pub owning_plugin_id: String,
    pub raw_last_opened: String,
    pub raw_date_created: String,
    pub is_favorite: bool,
    pub is_secret: bool,
    pub tags: Vec<String>,
    pub version: String,
    pub editor_choice: String,
    pub aliases: Vec<String>,
    #[serde(skip)]
    pub linked: Option<usize>,
}
impl Item {
    pub fn id(&self) -> (String, String) {
        (self.owning_plugin_id.clone(), key(&self.full_path))
    }
    pub fn path(&self) -> &Path {
        Path::new(&self.full_path)
    }
    pub fn folder(&self) -> &Path {
        if self.root_path.is_empty() {
            self.path()
        } else {
            Path::new(&self.root_path)
        }
    }
    pub fn preserve(&mut self, old: &Item) {
        self.is_secret = old.is_secret;
        self.is_favorite = old.is_favorite;
        self.tags = old.tags.clone();
        self.editor_choice = old.editor_choice.clone();
        if !old.raw_last_opened.is_empty() {
            self.raw_last_opened = old.raw_last_opened.clone();
        }
    }
    pub fn normalize_legacy(&mut self, engine: bool) {
        if self.version.is_empty() {
            let version = if engine {
                &self.name
            } else {
                &self.engine_version
            };
            self.version = version
                .trim_start_matches("Unreal Engine ")
                .trim_start_matches("Unreal ")
                .trim_start_matches("Unity ")
                .trim()
                .into();
        }
        if self.root_path.is_empty()
            && !engine
            && self.owning_plugin_id != UNITY
            && let Some(parent) = self.path().parent()
        {
            self.root_path = text(parent);
        }
    }
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Catalog {
    pub projects: Vec<Item>,
    pub engines: Vec<Item>,
    pub plugins: Vec<Plugin>,
}
fn identifier(s: &str) -> String {
    s.trim().trim_matches(['{', '}']).to_ascii_lowercase()
}
pub fn natural_version(s: &str) -> String {
    let mut result = String::new();
    let mut num = String::new();
    for c in s.to_lowercase().chars().chain([' ']) {
        if c.is_ascii_digit() {
            num.push(c)
        } else {
            if !num.is_empty() {
                result.push_str(&format!("{num:0>12}"));
                num.clear()
            }
            result.push(c)
        }
    }
    result
}
impl Catalog {
    pub fn engine_name(&self, id: &str) -> &str {
        match id {
            UE => "Unreal Engine",
            UNITY => "Unity",
            _ => self
                .plugins
                .iter()
                .find(|p| p.plugin_id == id)
                .map_or("Custom", |p| &p.engine_name),
        }
    }
    pub fn types(&self) -> Vec<(String, String)> {
        [
            (UE.into(), "Unreal Engine".into()),
            (UNITY.into(), "Unity".into()),
        ]
        .into_iter()
        .chain(
            self.plugins
                .iter()
                .map(|p| (p.plugin_id.clone(), p.engine_name.clone())),
        )
        .collect()
    }
    pub fn list(&self, engines: bool) -> &[Item] {
        if engines {
            &self.engines
        } else {
            &self.projects
        }
    }
    pub fn relink(&mut self) {
        // Require an unambiguous version or an explicit user selection.
        let mut versions = HashMap::<(&str, String), Vec<usize>>::new();
        let mut paths = HashMap::new();
        let mut groups = HashMap::<&str, Vec<usize>>::new();
        for (i, e) in self.engines.iter().enumerate() {
            let id = e.owning_plugin_id.as_str();
            groups.entry(id).or_default().push(i);
            paths.insert((id, key(&e.full_path)), i);
            for v in std::iter::once(&e.version).chain(&e.aliases) {
                let v = identifier(v);
                if v.is_empty() || v == "unknown" {
                    continue;
                }
                let hits = versions.entry((id, v)).or_default();
                if hits.last() != Some(&i) {
                    hits.push(i);
                }
            }
        }
        for p in &mut self.projects {
            let id = p.owning_plugin_id.as_str();
            p.linked = if !p.editor_choice.is_empty() {
                paths.get(&(id, key(&p.editor_choice))).copied()
            } else {
                let hits = if matches!(id, UE | UNITY) {
                    versions.get(&(id, identifier(&p.version)))
                } else {
                    groups.get(id)
                };
                hits.filter(|v| v.len() == 1).map(|v| v[0])
            };
        }
    }
    pub fn import(&mut self, mut incoming: Catalog) -> Result<()> {
        let mut ids: HashSet<_> = self.types().into_iter().map(|p| p.0).collect();
        for p in incoming.plugins {
            ensure!(
                !p.plugin_id.is_empty() && !matches!(p.plugin_id.as_str(), UE | UNITY),
                "Invalid custom plugin ID"
            );
            if ids.insert(p.plugin_id.clone()) {
                self.plugins.push(p);
            }
        }
        for engine in [false, true] {
            let (dest, src) = if engine {
                (&mut self.engines, &mut incoming.engines)
            } else {
                (&mut self.projects, &mut incoming.projects)
            };
            let mut seen: HashSet<_> = dest.iter().map(Item::id).collect();
            for mut item in src.drain(..) {
                ensure!(
                    ids.contains(&item.owning_plugin_id) && item.path().is_absolute(),
                    "Invalid or unknown project type in the selected cache."
                );
                item.normalize_legacy(engine);
                if seen.insert(item.id()) {
                    dest.push(item);
                }
            }
        }
        self.relink();
        Ok(())
    }
    pub fn cache_roots(&self) -> Vec<String> {
        let mut roots: Vec<_> = self
            .projects
            .iter()
            .chain(&self.engines)
            .filter_map(|i| i.path().ancestors().last().map(text))
            .collect();
        roots.sort_by_key(|s| key(s));
        roots.dedup_by_key(|s| key(s));
        roots
    }
}
pub fn clean_tags(input: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .map(String::from)
        .collect()
}
pub fn size_label(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut unit = "B";
    for u in ["KB", "MB", "GB", "TB", "PB"] {
        if v < 1024. {
            break;
        }
        v /= 1024.;
        unit = u
    }
    format!("{v:.1} {unit}")
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub search: String,
    pub sort: usize,
    pub favorite: bool,
    pub private: bool,
    pub installed: bool,
    pub tag: String,
}
pub const SORTS: [&str; 8] = [
    "Name (A–Z)",
    "Name (Z–A)",
    "Version (newest)",
    "Version (oldest)",
    "Last opened (recent)",
    "Last opened (oldest)",
    "Created (newest)",
    "Created (oldest)",
];
impl Filters {
    pub fn indices(&self, lib: &Catalog, id: &str, engines: bool) -> Vec<usize> {
        let q = self.search.trim().to_lowercase();
        let items = lib.list(engines);
        let mut result: Vec<_> = items
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.owning_plugin_id == id
                    && (engines
                        || ((!self.favorite || p.is_favorite)
                            && (!self.private || p.is_secret)
                            && (!self.installed || p.linked.is_some())
                            && (self.tag.is_empty() || p.tags.contains(&self.tag))))
                    && (q.is_empty()
                        || (!p.is_secret
                            && (p.name.to_lowercase().contains(&q)
                                || p.engine_version.to_lowercase().contains(&q)
                                || p.tags.iter().any(|t| t.to_lowercase().contains(&q)))))
            })
            .map(|(i, _)| i)
            .collect();
        result.sort_by_cached_key(|&i| {
            let it = &items[i];
            match self.sort {
                2 | 3 => natural_version(&it.version),
                4 | 5 => it.raw_last_opened.clone(),
                6 | 7 => it.raw_date_created.clone(),
                _ => it.name.to_lowercase(),
            }
        });
        if matches!(self.sort, 1 | 2 | 4 | 6) {
            result.reverse()
        }
        result
    }
}
pub fn exe_path(lib: &Catalog, e: &Item) -> Option<PathBuf> {
    let path = e.path();
    match e.owning_plugin_id.as_str() {
        UE => ["UnrealEditor.exe", "UE4Editor.exe"]
            .iter()
            .map(|name| path.join("Engine/Binaries/Win64").join(name))
            .find(|p| p.is_file()),
        UNITY => Some(path.join("Editor/Unity.exe")),
        id => lib
            .plugins
            .iter()
            .find(|p| p.plugin_id == id && p.can_scan_for_engines && p.validate().is_ok())
            .map(|p| path.join(&p.target_engine_executable)),
    }
}
