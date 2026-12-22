use crate::model::Plugin;
use crate::{
    app::{Launcher, Page, confirm},
    design::Theme,
    design::*,
    model::*,
    platform,
    scan::{self, Scan},
    store,
};
use anyhow::{Result, ensure};
use egui::*;
use std::{path::PathBuf, time::SystemTime};
#[derive(Default)]
pub struct ScanForm {
    pub targeted: bool,
    pub target: String,
    pub engines: bool,
    pub plugin: Plugin,
    pub paths: Vec<(PathBuf, bool)>,
}
impl ScanForm {
    pub(crate) fn new(targeted: bool) -> Self {
        Self {
            targeted,
            target: if targeted { String::new() } else { UE.into() },
            engines: !targeted,
            paths: platform::drives().into_iter().map(|p| (p, false)).collect(),
            ..Default::default()
        }
    }

    fn locations(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (p, selected) in &mut self.paths {
                ui.checkbox(selected, text(p));
            }
            if ui.button("+  Add folder").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                if let Some((_, v)) = self.paths.iter_mut().find(|(p, _)| *p == dir) {
                    *v = true
                } else {
                    self.paths.push((dir, true))
                }
            }
        });
    }
}
impl Launcher {
    pub(crate) fn welcome_prompt(&mut self, ctx: &Context, progress: f32) {
        let id = Id::new("welcome-scan");
        let area = Modal::default_area(id)
            .fade_in(false)
            .anchor(Align2::CENTER_CENTER, vec2(0., 28. * (1. - progress)));
        let t = self.t;
        let mut start = false;
        let mut skip = false;
        let response = Modal::new(id)
            .area(area)
            .backdrop_color(Color32::from_black_alpha((144. * progress) as u8))
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                ui.multiply_opacity(progress);
                Frame::new()
                    .inner_margin(26)
                    .corner_radius(18)
                    .fill(t.card)
                    .stroke((1., t.line))
                    .shadow(ui.visuals().window_shadow)
                    .show(ui, |ui| {
                        ui.set_width(462.);
                        ui.horizontal(|ui| {
                            let (b, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
                            ui.painter().rect_filled(b, 12, t.active);
                            icon(ui.painter(), b.center(), "\u{e8fe}", 22., t.blue);
                            ui.add_space(3.);
                            ui.label(bold("Scan for projects", 24.));
                        });
                        caption(
                            ui,
                            t,
                            "Choose drives or folders to find projects and installed editors. \
                             You can add more locations later with Deep Scan.",
                        );
                        ui.add_space(3.);
                        ui.label(bold("Where to search", 16.));
                        ScrollArea::vertical()
                            .max_height(148.)
                            .show(ui, |ui| self.form.locations(ui));
                        ui.add_space(6.);
                        ui.separator();
                        ui.horizontal(|ui| {
                            skip = ui.add_sized([108., 39.], Button::new("Not now")).clicked();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let ready = self.form.paths.iter().any(|(_, checked)| *checked);
                                let button =
                                    primary("Start scan", t.blue).min_size(vec2(126., 39.));
                                start = ui.add_enabled(ready, button).clicked();
                            });
                        });
                    });
            });
        if start || skip || response.should_close() {
            self.welcome_prompt_open = false;
            self.startup = None;
            if start {
                let result = self.begin_scan(ctx);
                self.feedback(result);
            }
            ctx.request_repaint();
        }
    }
    pub fn open_scan(&mut self, targeted: bool) {
        if self.scanning.is_some() {
            return;
        }
        self.form = ScanForm::new(targeted);
        self.navigate(Page::Scan);
    }
    pub(crate) fn begin_scan(&mut self, ctx: &Context) -> Result<()> {
        let f = &self.form;
        let roots: Vec<_> = f
            .paths
            .iter()
            .filter(|(_, v)| *v)
            .map(|(p, _)| p.clone())
            .collect();
        ensure!(!roots.is_empty(), "Select a drive or add a folder first.");
        let mut plan = Scan {
            roots,
            target: f.targeted.then(|| f.target.clone()),
            engines: f.engines,
            plugins: self.lib.plugins.clone(),
        };
        if f.targeted && f.target.is_empty() {
            let mut p = f.plugin.clone();
            p.engine_name = p.engine_name.trim().into();
            p.target_extension = format!(
                ".{}",
                p.target_extension
                    .trim()
                    .trim_start_matches('.')
                    .to_lowercase()
            );
            p.target_engine_executable = p.target_engine_executable.trim().to_owned();
            p.can_scan_for_engines = f.engines;
            p.plugin_id = format!(
                "custom_{:032x}",
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)?
                    .as_nanos()
            );
            p.validate()?;
            ensure!(
                !self
                    .lib
                    .types()
                    .iter()
                    .any(|(_, name)| name.eq_ignore_ascii_case(&p.engine_name)),
                "An application with this name already exists."
            );
            plan.target = Some(p.plugin_id.clone());
            plan.plugins.push(p);
        }
        let thread = plan.clone();
        self.progress = Default::default();
        self.message = None;
        self.scanning = Some((
            plan,
            scan::worker(ctx, move |flag, report| thread.run(flag, report)),
        ));
        self.back();
        ctx.request_repaint();
        Ok(())
    }
    pub fn scan_form(&mut self, ui: &mut Ui) {
        let t = self.t;
        let f = &mut self.form;
        ui.spacing_mut().item_spacing.y = 7.;
        if f.targeted {
            section(ui, t, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold("Application", 17.));
                    let title = if f.target.is_empty() {
                        "Custom application"
                    } else {
                        self.lib.engine_name(&f.target)
                    };
                    ComboBox::from_id_salt("plugin")
                        .selected_text(title)
                        .width(275.)
                        .show_ui(ui, |ui| {
                            for (id, title) in self.lib.types() {
                                if ui.selectable_value(&mut f.target, id, title).clicked() {
                                    f.engines = true
                                }
                            }
                            if ui
                                .selectable_value(
                                    &mut f.target,
                                    String::new(),
                                    "Custom application",
                                )
                                .clicked()
                            {
                                f.engines = false
                            }
                        });
                });
                if f.target.is_empty() {
                    ui.columns(2, |cols| {
                        let p = &mut f.plugin;
                        cols[0].label("Application name");
                        edit(&mut cols[0], &mut p.engine_name, "Blender");
                        cols[0].label("Project file extension");
                        edit(&mut cols[0], &mut p.target_extension, ".blend");
                        cols[0].horizontal_wrapped(|ui| {
                            if ui.button("Choose thumbnail").clicked()
                                && let Some(file) = rfd::FileDialog::new()
                                    .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
                                    .pick_file()
                            {
                                p.thumbnail_path = text(&file);
                                self.images.reset();
                            }
                            if !p.thumbnail_path.is_empty() && ui.button("Clear").clicked() {
                                p.thumbnail_path.clear()
                            }
                        });
                        let preview = Item {
                            name: if p.engine_name.is_empty() {
                                "My project".into()
                            } else {
                                format!("My {} project", p.engine_name)
                            },
                            owning_plugin_id: "preview".into(),
                            display_thumbnail: p.thumbnail_path.clone(),
                            engine_version: if p.engine_name.is_empty() {
                                "Custom".into()
                            } else {
                                p.engine_name.clone()
                            },
                            ..Default::default()
                        };
                        cols[1].label(bold("Preview", 15.));
                        let (b, _) = cols[1].allocate_exact_size(
                            vec2(cols[1].available_width().min(330.), CARD_H),
                            Sense::hover(),
                        );
                        cols[1].set_opacity(1.0);
                        card(&cols[1], t, &mut self.images, b, &preview, false);
                    });
                }
                let allowed = f.target.is_empty()
                    || matches!(f.target.as_str(), UE | UNITY)
                    || self
                        .lib
                        .plugins
                        .iter()
                        .any(|p| p.plugin_id == f.target && p.can_scan_for_engines);
                if !allowed {
                    f.engines = false
                }
                ui.add_enabled(
                    allowed,
                    Checkbox::new(&mut f.engines, "Also scan for installed editors"),
                );
                if f.engines && f.target.is_empty() {
                    ui.label("Editor executable name");
                    edit(ui, &mut f.plugin.target_engine_executable, "blender.exe");
                }
            });
        }
        section(ui, t, |ui| {
            ui.label(bold("Where to search", 18.));
            if !f.targeted {
                caption(
                    ui,
                    t,
                    "Search the selected locations for projects and editors across all active applications.",
                );
            }
            f.locations(ui);
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                self.back()
            }
            if ui.add(primary("Start scan", t.blue)).clicked() {
                let result = self.begin_scan(ui.ctx());
                self.feedback(result);
            }
        });
        ui.horizontal(|ui| {
            if ui.link("Change library folder").clicked() {
                self.move_cache()
            }
            ui.add(
                Label::new(RichText::new(text(&self.store.dir())).color(t.dim).small()).truncate(),
            );
        });
    }
    fn move_cache(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            match self.store.relocate(&folder, &self.lib) {
                Ok(()) => self.message = Some("Library folder updated.".into()),
                Err(e) => self.message = Some(format!("{e:#}")),
            }
        }
    }
    pub fn import(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose an Engine Project Launcher cache folder")
            .pick_folder()
        {
            let mut next = self.lib.clone();
            let before = (next.projects.len(), next.engines.len());
            let result = store::legacy(&folder).and_then(|lib| next.import(lib));
            if let Err(e) = result {
                self.message = Some(format!("Import failed. {e:#}"))
            } else if self.commit(next) {
                self.message = Some(format!(
                    "Added {} projects and {} editors. Existing entries kept.",
                    self.lib.projects.len() - before.0,
                    self.lib.engines.len() - before.1
                ))
            }
        }
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        let t = self.t;
        match self.settings_tab {
            1 => section(ui, t, |ui| {
                ui.label(bold("Theme", 19.));
                let dark = &mut self.store.settings.is_dark_mode;
                let before = *dark;
                ui.horizontal(|ui| {
                    ui.radio_value(dark, true, "Dark");
                    ui.radio_value(dark, false, "Light");
                });
                if before != *dark {
                    self.t = Theme::new(*dark);
                    self.t.apply(ui.ctx(), *dark);
                    self.save_settings();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.scanning.is_none(),
                        Button::new("Replay welcome animation"),
                    )
                    .clicked()
                {
                    self.start_welcome();
                    ui.ctx().request_repaint();
                }
            }),
            2 => {
                self.updater.show(
                    ui,
                    t,
                    self.scanning.is_none() && self.pending_save.is_none(),
                );
            }
            _ => {
                section(ui, t, |ui| {
                    ui.label(bold("Library location", 18.));
                    ui.add(Label::new(text(&self.store.dir())).selectable(true).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Open folder").clicked() {
                            self.feedback(platform::browse(&self.store.dir()))
                        }
                        if ui.button("Move library").clicked() {
                            self.move_cache()
                        }
                        if ui
                            .add_enabled(self.scanning.is_none(), Button::new("Import library"))
                            .on_hover_text("Choose a WPF or Rust library folder")
                            .clicked()
                        {
                            self.import()
                        }
                    });
                    if ui
                        .checkbox(&mut self.autorun, "Launch when Windows starts")
                        .changed()
                        && let Err(e) = platform::set_startup(self.autorun)
                    {
                        self.message = Some(format!("{e:#}"));
                        self.autorun = platform::startup();
                    }
                });
                ui.add_enabled_ui(self.scanning.is_none(),|ui|{
                    section(ui,t,|ui|{
                        ui.label(bold("Manage cached listings",18.));
                        caption(ui,t,"Clearing a listing removes its saved details. Project files stay on disk.");
                        for drive in self.lib.cache_roots(){
                            ui.horizontal_wrapped(|ui|{
                                ui.label(bold(&drive,15.));
                                if ui.button("Clear drive").clicked() && confirm("Clear drive listings?",&format!("Remove cached listings on {drive}?")){
                                    let mut next=self.lib.clone();
                                    next.projects.retain(|i|!inside(&i.full_path,&drive));next.engines.retain(|i|!inside(&i.full_path,&drive));self.reset_cache(next);
                                }
                            });
                        }
                        ui.separator();
                        for (id,name) in self.lib.types(){
                            ui.horizontal_wrapped(|ui|{
                                ui.add_sized([178.,34.],Label::new(bold(&name,15.)).truncate());
                                let clear=ui.button("Clear listings").clicked();
                                let uninstall=!matches!(id.as_str(),UE|UNITY)&&ui.button(RichText::new("Remove plugin").color(t.red)).clicked();
                                if (clear||uninstall)&&confirm("Confirm library change",&format!("Remove all {name} listings{}?",if uninstall{" and its plugin"}else{""})){
                                    let mut next=self.lib.clone();
                                    next.projects.retain(|i|i.owning_plugin_id!=id);next.engines.retain(|i|i.owning_plugin_id!=id);
                                    if uninstall{next.plugins.retain(|p|p.plugin_id!=id);}
                                    self.reset_cache(next);
                                }
                            });
                        }
                        ui.separator();
                        if ui.button(RichText::new("Reset Rust library").color(t.red)).clicked() && confirm("Reset library?","Remove all saved listings, tags, favourites and custom plugins from the Rust launcher?"){
                            self.reset_cache(Catalog::default())
                        }
                    });
                });
            }
        }
    }
    fn reset_cache(&mut self, next: Catalog) {
        if self.commit(next) {
            self.history.clear();
            self.images.reset();
            self.message = Some("Library updated.".into());
        }
    }
}
