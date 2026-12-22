use crate::{
    app::{Launcher, Page},
    model::{self, Plugin, *},
    platform,
    scan::{self, DriveStats, Scan, ScanEvent, measure},
    store::Store,
};
use egui::{Context, Event, Pos2, Rect, pos2, vec2};
use std::{fs, path::Path, sync::atomic::AtomicBool};
fn touch(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap()
}
fn custom() -> Plugin {
    Plugin {
        engine_name: "Blender".into(),
        target_extension: ".blend".into(),
        plugin_id: "custom_test".into(),
        can_scan_for_engines: true,
        target_engine_executable: "blender.exe".into(),
        ..Default::default()
    }
}
fn fixture(dir: &Path) -> Scan {
    touch(
        dir,
        "Unreal/Test/Test.uproject",
        r#"{ "EngineAssociation" : "5.1" }"#,
    );
    touch(dir, "Unreal/Test/Content/file.txt", "data");
    touch(dir, "Unreal/Test/Saved/Extra.uproject", "{}");
    touch(
        dir,
        "Engines/UE_5.10/Engine/Binaries/Win64/UnrealEditor.exe",
        "",
    );
    touch(
        dir,
        "Engines/source/Engine/Binaries/Win64/UnrealEditor.exe",
        "",
    );
    touch(
        dir,
        "Engines/source/Engine/Build/Build.version",
        r#"{"MajorVersion":5,"MinorVersion":1,"PatchVersion":2}"#,
    );
    touch(
        dir,
        "Unity game/ProjectSettings/ProjectVersion.txt",
        "m_EditorVersion: 6000.0.2f1\n",
    );
    touch(dir, "Unity installs/6000.0.2f1/Editor/Unity.exe", "");
    touch(dir, "Other/Ship.BLEND", "");
    touch(dir, "Editors/Blender/blender.exe", "");
    Scan {
        roots: vec![dir.into(), dir.join("Unreal")],
        target: None,
        engines: true,
        plugins: vec![custom()],
    }
}
fn run(plan: &Scan, lib: &mut Catalog) {
    let batch = plan.run(&AtomicBool::new(false), &mut |_| {}).unwrap();
    plan.merge(lib, batch)
}
#[test]
fn discovery_rescan_and_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let mut plan = fixture(dir.path());
    let mut lib = Catalog::default();
    run(&plan, &mut lib);
    assert_eq!(lib.projects.len(), 3);
    assert_eq!(lib.engines.len(), 4);
    for p in &lib.projects {
        let e = &lib.engines[p.linked.unwrap()];
        assert_eq!(p.owning_plugin_id, e.owning_plugin_id);
        if p.owning_plugin_id == UE {
            assert_eq!(e.version, "5.1");
            assert_eq!(e.aliases, ["5.1.2"])
        }
        if p.owning_plugin_id == UNITY {
            assert_eq!(p.version, "6000.0.2f1");
            assert!(exe_path(&lib, e).unwrap().is_file())
        }
    }
    let p = lib
        .projects
        .iter_mut()
        .find(|p| p.owning_plugin_id == UE)
        .unwrap();
    p.is_secret = true;
    p.is_favorite = true;
    p.tags = clean_tags("demo, Demo, multiplayer ");
    let bytes = serde_json::to_vec(&lib).unwrap();
    assert!(plan.run(&AtomicBool::new(true), &mut |_| {}).is_err());
    assert_eq!(serde_json::to_vec(&lib).unwrap(), bytes);
    plan.target = Some(UE.into());
    plan.engines = false;
    run(&plan, &mut lib);
    assert_eq!(lib.engines.len(), 4);
    let saved = lib
        .projects
        .iter()
        .find(|p| p.owning_plugin_id == UE)
        .unwrap();
    assert!(saved.is_favorite && saved.is_secret);
    assert_eq!(saved.tags, ["demo", "multiplayer"]);
    assert_eq!(lib.projects.len(), 3);
    assert!(measure(dir.path(), &AtomicBool::new(true), &mut |_| {}).is_err());
    assert!(
        measure(dir.path(), &AtomicBool::new(false), &mut |_| {})
            .unwrap()
            .ends_with(" B")
    );
}
#[test]
fn recycle_validation_and_custom_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Catalog::default();
    run(&fixture(dir.path()), &mut lib);
    let i = lib
        .projects
        .iter()
        .position(|p| p.owning_plugin_id == UE)
        .unwrap();
    lib.projects[i].root_path = text(dir.path());
    assert!(platform::recycle_target(&lib, i, dir.path()).is_err());
    let mut bad = custom();
    bad.target_engine_executable = "..\\other.exe".into();
    assert!(bad.validate().is_err());
    let mut bad = custom();
    bad.target_extension = ".cmd".into();
    assert!(bad.validate().is_err());
}
#[test]
fn legacy_import_roundtrip_and_move() {
    let base = tempfile::tempdir().unwrap();
    let previous = base.path().join("EngineProjectLauncher");
    let other = base.path().join("Legacy");
    let settings =
        serde_json::json!({"IsDarkMode":false,"CustomCacheLocation":other,"LaunchOnStartup":true})
            .to_string();
    touch(&previous, "settings.json", &settings);
    let project = r#"[{"Name":"Example","FullPath":"M:\\Old\\Example.uproject","RootPath":"M:\\Old","OwningPluginId":"native_unreal","EngineVersion":"Unreal 5.1","IsFavorite":true,"IsSecret":true,"RawLastOpened":"2025-10-10T02:10:59.23456+01:00"}]"#;
    touch(&other, "master_projects.json", project);
    touch(
        &other,
        "master_engines.json",
        r#"[{"Name":"Unreal Engine 5.1","FullPath":"C:\\UE_5.1","OwningPluginId":"native_unreal","EngineVersion":"Unreal Engine"}]"#,
    );
    touch(
        &other,
        "custom_plugins.json",
        &serde_json::to_string(&vec![custom()]).unwrap(),
    );
    let (mut store, mut lib, _) = Store::open(base.path()).unwrap();
    assert!(!store.first_run);
    assert!(!store.settings.is_dark_mode);
    assert_eq!(lib.projects[0].linked, Some(0));
    assert_eq!(lib.plugins.len(), 1);
    assert!(lib.projects[0].is_favorite && lib.projects[0].is_secret);
    assert_eq!(date(&lib.projects[0].raw_last_opened), "Oct 10, 2025");
    assert!(Store::open(base.path()).is_err());
    assert!(store.relocate(&other, &lib).is_err());
    lib.projects[0].tags.push("playtest".into());
    let new = base.path().join("New");
    fs::create_dir(&new).unwrap();
    store.relocate(&new, &lib).unwrap();
    drop(store);
    let (store, lib, _) = Store::open(base.path()).unwrap();
    assert_eq!(store.dir(), new);
    assert_eq!(lib.projects[0].tags, ["playtest"]);
    assert_eq!(
        fs::read_to_string(other.join("master_projects.json")).unwrap(),
        project
    );
    assert_eq!(
        fs::read_to_string(previous.join("settings.json")).unwrap(),
        settings
    );
}
#[test]
fn corrupt_library_never_overwritten() {
    let root = tempfile::tempdir().unwrap();
    let file = "EngineProjectLauncherRust/epl-library.json";
    touch(root.path(), file, "[[");
    assert!(Store::open(root.path()).is_err());
    assert_eq!(fs::read_to_string(root.path().join(file)).unwrap(), "[[");
}
fn sample(n: usize) -> Catalog {
    let names = [
        "Ashfall",
        "Beacon",
        "Cloudbreak",
        "Drift",
        "Evergreen",
        "Frostline",
        "Glass Harbor",
        "High Tide",
        "Iron Peak",
    ];
    let versions = [
        "5.6", "5.5", "4.27", "5.6", "5.4", "5.6", "5.5", "5.6", "5.3",
    ];
    let mut lib = Catalog::default();
    for ver in ["5.6", "5.5", "5.4", "5.3"] {
        lib.engines.push(Item {
            name: format!("Unreal Engine {ver}"),
            version: ver.into(),
            owning_plugin_id: UE.into(),
            full_path: format!("D:\\UE_{ver}"),
            ..Default::default()
        })
    }
    lib.projects = (0..n)
        .map(|i| {
            let name = names
                .get(i)
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Project {i:05}"));
            let ver = versions[i % 9];
            Item {
                full_path: format!("D:\\Projects\\{name}\\{name}.uproject"),
                root_path: format!("D:\\Projects\\{name}"),
                name,
                engine_version: format!("Unreal {ver}"),
                version: ver.into(),
                owning_plugin_id: UE.into(),
                is_secret: i == 4,
                is_favorite: matches!(i, 0 | 5 | 7),
                raw_last_opened: format!("2026-12-{:02}", 20 - i % 20),
                raw_date_created: "2026-05-19".into(),
                ..Default::default()
            }
        })
        .collect();
    lib.relink();
    lib
}
#[test]
fn filter_and_match() {
    let mut lib = sample(12);
    let f = Filters {
        favorite: true,
        ..Default::default()
    };
    assert_eq!(f.indices(&lib, UE, false).len(), 3);
    let f = Filters {
        search: "ASH".into(),
        ..Default::default()
    };
    assert_eq!(f.indices(&lib, UE, false), [0]);
    lib.projects[0].version = "5".into();
    lib.relink();
    assert_eq!(lib.projects[0].linked, None);
    lib.projects[0].editor_choice = lib.engines[0].full_path.clone();
    lib.relink();
    assert_eq!(lib.projects[0].linked, Some(0));
    assert!(model::natural_version("5.10") > model::natural_version("5.9"));
    assert!(!inside(r"D:\Projects2\A", r"D:\Projects"));
    assert!(inside(r"D:\Projects\A", "d:/"));
}
fn frame(
    ctx: &Context,
    app: &mut Launcher,
    w: f32,
    h: f32,
    events: Vec<Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            events,
            ..Default::default()
        },
        |ctx| app.render_test(ctx),
    )
}
fn timed(ctx: &Context, app: &mut Launcher, time: f64, events: Vec<Event>) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1270., 720.))),
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| app.render_test(ctx),
    )
}
fn find_text(out: &egui::FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| {
        if let egui::Shape::Text(label) = &s.shape
            && label.galley.text() == text
        {
            return Some(label.pos + label.galley.size() * 0.5);
        }
        None
    })
}

#[test]
fn welcome_once_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    let (store, lib, notice) = Store::open(dir.path()).unwrap();
    assert!(store.first_run);
    let ctx = Context::default();
    let mut app = Launcher::new(&ctx, store, lib, notice);
    ctx.style_mut(|s| s.animation_time = 0.1);
    let first = timed(&ctx, &mut app, 10., vec![]);
    assert!(find_text(&first, "Dashboard").is_none());
    let buttons = timed(&ctx, &mut app, 11., vec![]);
    assert!(find_text(&buttons, "Home Dashboard").is_some());
    assert!(find_text(&buttons, "Scan for projects").is_none());
    timed(&ctx, &mut app, 11.3, vec![]);
    let out = timed(&ctx, &mut app, 11.6, vec![]);
    assert!(app.form.paths.iter().all(|(_, checked)| !checked));
    let start = find_text(&out, "Start scan").unwrap();
    click(&ctx, &mut app, start.x, start.y);
    assert!(app.welcome_prompt_open && app.scanning.is_none());
    let skip = find_text(&out, "Not now").unwrap();
    click(&ctx, &mut app, skip.x, skip.y);
    assert!(!app.welcome_prompt_open && app.scanning.is_none());
    assert_eq!(app.page, Page::Home);
    drop(app);
    let (store, lib, notice) = Store::open(dir.path()).unwrap();
    assert!(!store.first_run);
    let ctx = Context::default();
    let mut app = Launcher::new(&ctx, store, lib, notice);
    assert!(!app.welcome_prompt_open);
    ctx.style_mut(|s| s.animation_time = 0.);
    app.navigate(Page::Settings);
    app.settings_tab = 1;
    let out = timed(&ctx, &mut app, 0., vec![]);
    let replay = find_text(&out, "Replay welcome animation").unwrap();
    click(&ctx, &mut app, replay.x, replay.y);
    let out = timed(&ctx, &mut app, 0.1, vec![]);
    assert!(app.welcome_prompt_open && find_text(&out, "Scan for projects").is_some());
    assert!(app.scanning.is_none());
}

#[test]
fn welcome_skip_and_scan_selected_folder() {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    touch(project.path(), "Demo/Demo.uproject", "{}");
    let (store, lib, notice) = Store::open(dir.path()).unwrap();
    let ctx = Context::default();
    let mut app = Launcher::new(&ctx, store, lib, notice);
    ctx.style_mut(|s| s.animation_time = 0.1);
    timed(&ctx, &mut app, 0., vec![]);
    let escape = || Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    timed(&ctx, &mut app, 0.12, vec![escape()]);
    let out = timed(&ctx, &mut app, 0.14, vec![]);
    assert!(find_text(&out, "Scan for projects").is_some());
    timed(&ctx, &mut app, 0.16, vec![escape()]);
    assert!(!app.welcome_prompt_open && app.scanning.is_none());
    app.start_welcome();
    app.form.paths = vec![(project.path().to_owned(), true)];
    timed(&ctx, &mut app, 0.2, vec![]);
    timed(&ctx, &mut app, 1.8, vec![]);
    let out = timed(&ctx, &mut app, 1.9, vec![]);
    let start = find_text(&out, "Start scan").unwrap();
    click(&ctx, &mut app, start.x, start.y);
    assert!(!app.welcome_prompt_open);
    let timeout = std::time::Instant::now();
    while app.scanning.is_some() {
        assert!(timeout.elapsed() < std::time::Duration::from_secs(5));
        frame(&ctx, &mut app, 1270., 720., vec![]);
        std::thread::yield_now();
    }
    assert_eq!(app.lib.projects.len(), 1);
    assert_eq!(app.lib.projects[0].name, "Demo");
}

#[test]
fn stationary_title_and_search_during_tab_slide() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    let ctx = Context::default();
    let mut app = Launcher::new(&ctx, store, sample(100), None);
    ctx.style_mut(|s| s.animation_time = 0.1);
    timed(&ctx, &mut app, -2., vec![]);
    timed(&ctx, &mut app, 0., vec![]);
    app.navigate(Page::Grid(UE.into(), false));
    let first = timed(&ctx, &mut app, 0.01, vec![]);
    let middle = timed(&ctx, &mut app, 0.07, vec![]);
    let end = timed(&ctx, &mut app, 0.2, vec![]);
    for text in ["Unreal Engine Projects", "Filters"] {
        let pos = find_text(&first, text).unwrap();
        assert_eq!(find_text(&middle, text), Some(pos));
        assert_eq!(find_text(&end, text), Some(pos));
    }
    let start = find_text(&first, "Ashfall").unwrap();
    let mid = find_text(&middle, "Ashfall").unwrap();
    let stop = find_text(&end, "Ashfall").unwrap();
    assert!(start.x > mid.x && mid.x > stop.x);
    assert_eq!(start.y, stop.y);
    assert!((start.x - stop.x - 16.).abs() < 1.);
    app.navigate(Page::Grid(UE.into(), false));
    assert_eq!(
        find_text(&timed(&ctx, &mut app, 0.3, vec![]), "Ashfall"),
        Some(stop)
    );
}

fn click(ctx: &Context, app: &mut Launcher, x: f32, y: f32) {
    let pos = pos2(x, y);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            1270.,
            720.,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    frame(ctx, app, 1270., 720., vec![]);
}
#[test]
fn navigation_and_virtualization() {
    let base = tempfile::tempdir().unwrap();
    let (s, _, _) = Store::open(base.path()).unwrap();
    let ctx = Context::default();
    let mut app = Launcher::new(&ctx, s, sample(10000), None);
    timed(&ctx, &mut app, 0., vec![]);
    timed(&ctx, &mut app, 1.6, vec![]);
    frame(&ctx, &mut app, 1270., 720., vec![]);
    frame(&ctx, &mut app, 1270., 720., vec![]);
    click(&ctx, &mut app, 80., 202.);
    assert_eq!(app.page, Page::Grid(UE.into(), false));
    let frame1 = frame(&ctx, &mut app, 1270., 720., vec![]);
    assert!(frame1.shapes.len() < 1000);
    assert_eq!(app.results.len(), 10000);
    click(&ctx, &mut app, 544., 210.);
    assert!(!app.lib.projects[0].is_favorite);
    assert_eq!(app.page, Page::Grid(UE.into(), false));
    click(&ctx, &mut app, 513., 210.);
    assert!(app.lib.projects[0].is_secret);
    click(&ctx, &mut app, 513., 210.);
    assert!(!app.lib.projects[0].is_secret);
    click(&ctx, &mut app, 280., 147.);
    assert!(app.show_filters);
    click(&ctx, &mut app, 280., 147.);
    assert!(!app.show_filters);
    click(&ctx, &mut app, 370., 270.);
    assert_eq!(app.page, Page::Detail(0, false));
    app.back();
    app.filters.search = "no matches".into();
    app.needs_filter = true;
    frame(&ctx, &mut app, 920., 570., vec![]);
    assert!(app.results.is_empty());
}

#[test]
fn returning_profiles_replay_the_intro_without_a_prompt() {
    let base = tempfile::tempdir().unwrap();
    let (store, _, _) = Store::open(base.path()).unwrap();
    store.save(&sample(12)).unwrap();
    drop(store);
    for _ in 0..2 {
        let (store, lib, notice) = Store::open(base.path()).unwrap();
        let ctx = Context::default();
        let mut app = Launcher::new(&ctx, store, lib, notice);
        ctx.style_mut(|s| s.animation_time = 0.1);
        let opening = timed(&ctx, &mut app, 0., vec![]);
        assert!(app.startup.is_some() && find_text(&opening, "Dashboard").is_none());
        let dashboard = timed(&ctx, &mut app, 1.6, vec![]);
        assert!(app.startup.is_none() && !app.welcome_prompt_open && app.scanning.is_none());
        assert!(find_text(&dashboard, "Dashboard").is_some());
        assert!(find_text(&dashboard, "Scan for projects").is_none());
        assert_eq!(app.lib.projects.len(), 12);
    }
}

#[test]
fn returning_to_library_slides_the_menu_and_grid_from_opposite_sides() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    let ctx = Context::default();
    let mut lib = sample(100);
    lib.plugins = vec![custom(); 4];
    let mut app = Launcher::new(&ctx, store, lib, None);
    ctx.style_mut(|s| s.animation_time = 0.1);
    timed(&ctx, &mut app, 0., vec![]);
    app.navigate(Page::Grid(UE.into(), false));
    timed(&ctx, &mut app, 2., vec![]);
    timed(&ctx, &mut app, 2.5, vec![]);
    app.navigate(Page::Settings);
    timed(&ctx, &mut app, 3., vec![]);
    app.back();
    let enter = timed(&ctx, &mut app, 4., vec![]);
    let settled = timed(&ctx, &mut app, 4.4, vec![]);
    for (text, dx) in [
        ("Home Dashboard", -18.),
        ("Ashfall", 16.),
        ("Filters", 0.),
        ("Unreal Engine Projects", 0.),
    ] {
        let start = find_text(&enter, text).unwrap();
        let end = find_text(&settled, text).unwrap();
        assert!(
            (start.x - end.x - dx).abs() < 1.,
            "{text}: {start:?} -> {end:?}"
        );
        assert_eq!(start.y, end.y);
    }
}

fn scanning_fixture(ctx: &Context, store: Store) -> Launcher {
    let mut lib = sample(100);
    for i in 0..5 {
        lib.plugins.push(Plugin {
            plugin_id: format!("custom_{i}"),
            engine_name: format!("Plugin {i}"),
            ..custom()
        });
    }
    let mut app = Launcher::new(ctx, store, lib, None);
    app.startup = None;
    app.page = Page::Grid(UE.into(), false);
    app.scanning = Some((
        Scan::default(),
        scan::worker(ctx, |stop, _| {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(Default::default())
        }),
    ));
    app.progress.update(
        ScanEvent::Drives(vec![
            "Drive C:".into(),
            "Drive D:".into(),
            "Drive M:".into(),
        ]),
        0.,
    );
    for (index, percent, folders, projects, editors) in [
        (1, 38, 1_243_810, 98, 2),
        (2, 11, 100_000_000, 234, 12),
        (0, 64, 42_685, 137, 4),
    ] {
        app.progress.update(
            ScanEvent::Update(
                index,
                DriveStats {
                    percent: Some(percent),
                    folders,
                    projects,
                    editors,
                },
            ),
            0.,
        );
    }
    app
}

#[test]
fn scan_card_is_stable_and_can_be_paged_and_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    let ctx = Context::default();
    let mut app = scanning_fixture(&ctx, store);
    ctx.style_mut(|s| s.animation_time = 0.1);
    let initial = timed(&ctx, &mut app, 0., vec![]);
    let center = find_text(&initial, "Drive C:").unwrap();
    let stop = find_text(&initial, "Stop scan").unwrap();
    for i in 1..=30 {
        app.progress.update(
            ScanEvent::Update(
                i % 3,
                DriveStats {
                    percent: Some(31),
                    folders: 1000 + i,
                    projects: 58,
                    editors: 1,
                },
            ),
            i as f64 / 10.,
        );
        let out = timed(&ctx, &mut app, i as f64 / 10., vec![]);
        assert_eq!(find_text(&out, "Drive C:"), Some(center));
        assert_eq!(find_text(&out, "Stop scan"), Some(stop));
    }
    timed(&ctx, &mut app, 4., vec![]);
    let next = timed(&ctx, &mut app, 4.5, vec![]);
    assert_eq!(find_text(&next, "Drive D:"), Some(center));
    assert!(find_text(&next, "1,028").is_some());
    click(&ctx, &mut app, 36., center.y);
    let previous = timed(&ctx, &mut app, 5., vec![]);
    assert_eq!(find_text(&previous, "Drive C:"), Some(center));
    app.show_filters = true;
    let filters = timed(&ctx, &mut app, 5.1, vec![]);
    assert_eq!(find_text(&filters, "Stop scan"), Some(stop));
    click(&ctx, &mut app, stop.x, stop.y);
    assert!(
        app.scanning
            .as_ref()
            .is_none_or(|(_, task)| task.cancelled())
    );
}

#[test]
fn scan_rotation_skips_inactive_drives_and_releases_the_footer_after_completion() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = Store::open(dir.path()).unwrap();
    let ctx = Context::default();
    let mut app = scanning_fixture(&ctx, store);
    ctx.style_mut(|s| s.animation_time = 0.);
    let totals = DriveStats {
        percent: Some(100),
        folders: 12_345,
        projects: 10,
        editors: 2,
    };
    app.progress.update(ScanEvent::Update(0, totals), 0.);
    app.progress
        .update(ScanEvent::Update(1, DriveStats::default()), 0.);
    let first = timed(&ctx, &mut app, 0., vec![]);
    assert!(find_text(&first, "Drive C:").is_some());
    for time in [4., 8.] {
        let out = timed(&ctx, &mut app, time, vec![]);
        assert!(find_text(&out, "Drive M:").is_some());
    }
    app.scanning = None;
    app.progress.complete(totals, 9.);
    let done = timed(&ctx, &mut app, 9., vec![]);
    for label in ["All drives", "100%", "12,345", "Done"] {
        assert!(find_text(&done, label).is_some(), "{label}");
    }
    let after = timed(&ctx, &mut app, 10.7, vec![]);
    assert!(find_text(&after, "All drives").is_none());
    assert!(find_text(&after, "Deep Scan (All)").is_some());
}

#[test]
fn volume_reports_one_final_snapshot_for_overlapping_roots() {
    let dir = tempfile::tempdir().unwrap();
    let plan = fixture(dir.path());
    let mut messages = Vec::new();
    let batch = plan
        .run(&AtomicBool::new(false), &mut |e| messages.push(e))
        .unwrap();
    assert!(matches!(&messages[0],ScanEvent::Drives(names) if names.len()==1));
    assert!(matches!(&messages[1],ScanEvent::Update(0,s) if s.percent==Some(0)));
    let Some(ScanEvent::Update(0, last)) = messages.last() else {
        panic!("missing drive summary")
    };
    assert_eq!(last.percent, Some(100));
    assert_eq!(
        (last.folders, last.projects, last.editors),
        (batch.dirs, 3, 4)
    );
}

#[test]
fn counts_are_isolated_on_parallel_volumes() {
    // Use two disposable subfolders only. This exercises the parallel path
    // when the build checkout is on a different drive from the OS temp dir.
    let os = tempfile::tempdir().unwrap();
    let build = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let root = |path: &Path| key(&text(path.ancestors().last().unwrap()));
    let a = root(os.path());
    let b = root(build.path());
    if a == b {
        eprintln!("Temp and checkout share one volume, parallel test skipped");
        return;
    }
    touch(os.path(), "Alpha/Alpha.uproject", "{}");
    touch(build.path(), "Beta/Beta.uproject", "{}");
    touch(build.path(), "Gamma/Gamma.uproject", "{}");
    touch(build.path(), "Unity_6/Editor/Unity.exe", "");
    let plan = Scan {
        roots: vec![
            build.path().into(),
            os.path().into(),
            build.path().join("Beta"),
        ],
        engines: true,
        ..Default::default()
    };
    let mut messages = vec![];
    let batch = plan
        .run(&AtomicBool::new(false), &mut |msg| messages.push(msg))
        .unwrap();
    let ScanEvent::Drives(names) = &messages[0] else {
        panic!("missing drive list")
    };
    eprintln!("Parallel scan of test folders on {names:?}");
    assert_eq!(names.len(), 2);
    let mut stats = [DriveStats::default(); 2];
    for msg in &messages[1..] {
        let ScanEvent::Update(i, s) = msg else {
            panic!("drive order changed")
        };
        assert!(s.percent >= stats[*i].percent);
        stats[*i] = *s;
    }
    let first = usize::from(a > b);
    assert_eq!(
        stats[first],
        DriveStats {
            percent: Some(100),
            folders: 2,
            projects: 1,
            editors: 0
        }
    );
    assert_eq!(
        stats[1 - first],
        DriveStats {
            percent: Some(100),
            folders: 5,
            projects: 2,
            editors: 1
        }
    );
    assert_eq!(
        (
            batch.dirs,
            batch.found.projects.len(),
            batch.found.engines.len()
        ),
        (7, 3, 1)
    );
}

#[test]
#[ignore = "Renders the scan card on DirectX 12"]
fn capture_scan_card() {
    fs::create_dir_all("screenshots").unwrap();
    let mut frames = [
        ("progress", 1270, 720, true, 1.),
        ("progress-small", 920, 570, true, 4.5),
        ("progress-light", 920, 570, false, 8.5),
    ]
    .map(|(name, w, h, dark, time)| (format!("screenshots/{name}.png"), w, h, dark, time))
    .to_vec();
    if std::env::var_os("EPL_CAPTURE_SEQUENCE").is_some() {
        fs::create_dir_all("target/scan-frames").unwrap();
        for i in 0..48 {
            let time = (i / 16 + 1) as f64 * 4. + (i % 16) as f64 / 50.;
            frames.push((
                format!("target/scan-frames/{i:03}.png"),
                1270,
                720,
                true,
                time,
            ));
        }
    }
    for (path, w, h, dark, time) in frames {
        let dir = tempfile::tempdir().unwrap();
        let (mut store, _, _) = Store::open(dir.path()).unwrap();
        store.settings.is_dark_mode = dark;
        let ctx = Context::default();
        let mut app = scanning_fixture(&ctx, store);
        ctx.style_mut(|s| s.animation_time = 0.1);
        let mut out = egui::FullOutput::default();
        for instant in [0., 0.5, 4., 4.5, 8., 8.5, 12., time]
            .into_iter()
            .filter(|x| *x <= time)
        {
            out.append(ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                    time: Some(instant),
                    ..Default::default()
                },
                |ctx| app.render_test(ctx),
            ));
        }
        crate::graphics::capture(&ctx, out, w, h, &path);
    }
}
#[test]
#[ignore = "Requires DirectX 12 and writes optional preview PNGs"]
fn capture_ui() {
    fs::create_dir_all("screenshots").unwrap();
    for (name, w, h) in [
        ("dark", 1270, 720),
        ("light", 1270, 720),
        ("small", 920, 570),
        ("dashboard", 1270, 720),
        ("welcome", 1270, 720),
        ("detail", 1270, 720),
        ("custom", 1270, 720),
        ("scan", 920, 570),
        ("settings", 1270, 720),
        ("updates", 920, 570),
        ("filters", 1270, 720),
    ] {
        let base = tempfile::tempdir().unwrap();
        let (mut store, _, _) = Store::open(base.path()).unwrap();
        store.settings.is_dark_mode = name != "light";
        store.settings.custom_cache_location = r"D:\EPL\Cache".into();
        let ctx = Context::default();
        let mut app = Launcher::new(
            &ctx,
            store,
            sample(if name == "welcome" { 0 } else { 100 }),
            None,
        );
        ctx.style_mut(|s| s.animation_time = 0.);
        match name {
            "welcome" => app.lib = Catalog::default(),
            "dashboard" => (),
            "detail" => {
                app.page = Page::Detail(0, false);
                app.size = "12.4 GB".into();
            }
            "custom" | "scan" => app.open_scan(name == "custom"),
            "settings" | "updates" => {
                app.page = Page::Settings;
                app.settings_tab = if name == "updates" { 2 } else { 0 };
            }
            _ => {
                app.page = Page::Grid(UE.into(), false);
                app.show_filters = name == "filters";
            }
        }
        let mut out = frame(&ctx, &mut app, w as f32, h as f32, vec![]);
        for _ in 0..2 {
            out.append(frame(&ctx, &mut app, w as f32, h as f32, vec![]));
        }
        crate::graphics::capture(&ctx, out, w, h, &format!("screenshots/{name}.png"));
    }
}

#[test]
#[ignore = "Renders the first-run sequence on DirectX 12"]
fn capture_motion() {
    fs::create_dir_all("screenshots").unwrap();
    let frames: Vec<_> = if std::env::var_os("EPL_CAPTURE_SEQUENCE").is_some() {
        fs::create_dir_all("target/intro").unwrap();
        (0..=75)
            .map(|i| (format!("target/intro/{i:03}.png"), i as f64 / 50.))
            .collect()
    } else {
        [
            ("rail", 0.2),
            ("corner", 0.49),
            ("header", 0.61),
            ("buttons", 0.95),
            ("dialog", 1.6),
        ]
        .map(|(name, time)| (format!("screenshots/intro-{name}.png"), time))
        .into()
    };
    for (path, time) in frames {
        let dir = tempfile::tempdir().unwrap();
        let (store, lib, notice) = Store::open(dir.path()).unwrap();
        let ctx = Context::default();
        let mut app = Launcher::new(&ctx, store, lib, notice);
        app.form.paths = vec![
            ("C:\\".into(), false),
            ("D:\\".into(), false),
            ("E:\\".into(), false),
        ];
        ctx.style_mut(|s| s.animation_time = 0.1);
        let mut out = timed(&ctx, &mut app, 0., vec![]);
        for _ in 0..3 {
            out.append(timed(&ctx, &mut app, time, vec![]));
        }
        crate::graphics::capture(&ctx, out, 1270, 720, &path);
    }
}

#[test]
fn background_scan_commits_only_completed_results() {
    let local = tempfile::tempdir().unwrap();
    let projects = tempfile::tempdir().unwrap();
    let plan = fixture(projects.path());
    let (store, _, _) = Store::open(local.path()).unwrap();
    let ctx = Context::default();
    let lib = Catalog {
        plugins: plan.plugins.clone(),
        ..Default::default()
    };
    let mut app = Launcher::new(&ctx, store, lib, None);
    for cancel in [true, false] {
        app.open_scan(false);
        app.form.paths = vec![(projects.path().to_owned(), true)];
        app.begin_scan(&ctx).unwrap();
        if cancel {
            app.scanning.as_ref().unwrap().1.stop();
        }
        let started = std::time::Instant::now();
        while app.scanning.is_some() {
            frame(&ctx, &mut app, 1270., 720., vec![]);
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.lib.projects.len(), if cancel { 0 } else { 3 });
    }
    drop(app);
    let (_, saved, _) = Store::open(local.path()).unwrap();
    assert_eq!(saved.projects.len(), 3);
    assert_eq!(saved.engines.len(), 4);
}
#[test]
fn exact_build_version() {
    let current = std::env::current_exe().unwrap();
    assert_eq!(
        platform::file_version(&current),
        Some(format!("{}.0", env!("CARGO_PKG_VERSION")))
    );
}
