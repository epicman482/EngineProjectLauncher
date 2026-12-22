use crate::{
    app::{Launcher, Page, confirm},
    design::*,
    model::*,
    motion::{Intro, Pose},
    platform,
};
use egui::*;
use std::{collections::BTreeSet, time::SystemTime};
impl Launcher {
    pub fn filter_panel(&mut self, ui: &mut Ui) {
        let t = self.t;
        let Page::Grid(id, engines) = &self.page else {
            return;
        };
        let before = self.filters.clone();
        if nav(
            ui,
            t,
            "Back to library",
            "\u{e72b}",
            false,
            false,
            Intro::DONE,
        ) {
            self.show_filters = false;
        }
        ui.separator();
        ui.label(bold("Sort by", 15.));
        ComboBox::from_id_salt("sort")
            .width(ui.available_width())
            .selected_text(SORTS[self.filters.sort])
            .show_ui(ui, |ui| {
                for (i, label) in SORTS.iter().enumerate().take(if *engines { 4 } else { 8 }) {
                    ui.selectable_value(&mut self.filters.sort, i, *label);
                }
            });
        if !engines {
            ui.add_space(5.);
            ui.label(bold("Quick filters", 15.));
            ui.checkbox(&mut self.filters.favorite, "Favourites only");
            ui.checkbox(&mut self.filters.private, "Private only");
            ui.checkbox(&mut self.filters.installed, "Hide missing engines");
            let tags: BTreeSet<_> = self
                .lib
                .projects
                .iter()
                .filter(|p| p.owning_plugin_id == *id && !p.is_secret)
                .flat_map(|p| p.tags.iter().map(String::as_str))
                .collect();
            if !tags.is_empty() {
                ui.label(bold("Tags", 15.));
                ui.selectable_value(&mut self.filters.tag, String::new(), "All tags");
                for tag in tags {
                    ui.selectable_value(&mut self.filters.tag, tag.to_owned(), tag);
                }
            }
        }
        if ui.button("Clear filters").clicked() {
            self.filters = Filters::default()
        }
        if before != self.filters {
            self.needs_filter = true;
            self.reset_scroll = true;
        }
    }
    pub fn grid(&mut self, ui: &mut Ui, id: &str, engines: bool, slide: Pose) {
        let t = self.t;
        ui.horizontal(|ui| {
            let (b, btn) = ui.allocate_exact_size(vec2(99., 42.), Sense::click());
            btn.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Filters"));
            ui.painter().rect(
                b,
                8,
                if btn.hovered() || btn.has_focus() {
                    t.hover
                } else if self.show_filters || self.filters != Filters::default() {
                    t.active
                } else {
                    t.tile
                },
                (1., t.line),
                StrokeKind::Inside,
            );
            icon(
                ui.painter(),
                b.left_center() + vec2(21., 0.),
                "\u{e71c}",
                15.,
                t.mid,
            );
            line(
                ui.painter(),
                b.left_center() + vec2(39., 0.),
                57.,
                "Filters",
                font(15., "med"),
                t.text,
            );
            if btn.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.show_filters = !self.show_filters;
            }
            let resp = ui.add(
                TextEdit::singleline(&mut self.filters.search)
                    .margin(Margin {
                        left: 40,
                        right: 14,
                        top: 11,
                        bottom: 11,
                    })
                    .hint_text(
                        RichText::new(if engines {
                            "Search versions"
                        } else {
                            "Search projects, versions and tags"
                        })
                        .color(t.dim),
                    )
                    .desired_width(f32::INFINITY),
            );
            icon(
                ui.painter(),
                resp.rect.left_center() + vec2(21., 0.),
                "\u{e721}",
                16.,
                t.dim,
            );
            if self.search_focus {
                resp.request_focus();
                self.search_focus = false;
            }
            if resp.changed() {
                self.needs_filter = true;
                self.reset_scroll = true
            }
        });
        ui.add_space(10.);
        // The search bar is common to all grids. Only slide the results.
        let mut results = Pose::STILL.child(ui, ui.available_rect_before_wrap());
        let ui = &mut results;
        if self.needs_filter {
            self.results = self.filters.indices(&self.lib, id, engines);
            self.needs_filter = false;
        }
        if self.results.is_empty() {
            let mut empty = slide.child(ui, ui.available_rect_before_wrap());
            let ui = &mut empty;
            ui.add_space(62.);
            ui.vertical_centered(|ui| {
                if self.filters != Filters::default() {
                    ui.label(bold("No matches", 22.));
                    if ui.button("Clear search and filters").clicked() {
                        self.filters = Filters::default();
                        self.needs_filter = true
                    }
                } else {
                    ui.label(bold(
                        if engines {
                            "No editor versions found"
                        } else {
                            "No projects found"
                        },
                        22.,
                    ));
                    if self.scanning.is_none()
                        && ui.add(primary("Choose folders to scan", t.blue)).clicked()
                    {
                        self.open_scan(true);
                        self.form.target = id.to_owned();
                        self.form.engines = true;
                    }
                }
            });
            return;
        }
        let gap = 14.;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        let cols = ((ui.available_width() + gap - 14.) / (300. + gap))
            .floor()
            .max(1.) as usize;
        let mut scroll = ScrollArea::vertical()
            .id_salt((id, engines))
            .auto_shrink([false, false]);
        if self.reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.);
            self.reset_scroll = false;
        }
        let mut clicked = None;
        scroll.show_rows(ui, CARD_H, self.results.len().div_ceil(cols), |ui, rows| {
            ui.multiply_opacity(slide.opacity);
            let width = ui.available_width();
            let w = (width - gap * (cols - 1) as f32) / cols as f32;
            for row in rows {
                let (area, _) = ui.allocate_exact_size(vec2(width, CARD_H), Sense::hover());
                for col in 0..cols {
                    let Some(&i) = self.results.get(row * cols + col) else {
                        break;
                    };
                    let rect = r(area.left() + col as f32 * (w + gap), area.top(), w, CARD_H)
                        .translate(slide.offset);
                    let item = &self.lib.list(engines)[i];
                    if let Some(action) = card(ui, t, &mut self.images, rect, item, engines) {
                        clicked = Some((i, action))
                    }
                }
            }
        });
        if let Some((i, a)) = clicked {
            self.action(ui.ctx(), i, engines, a)
        }
    }
    fn action(&mut self, ctx: &Context, i: usize, engine: bool, action: Action) {
        match action {
            Action::Open => {
                if self.lib.list(engine)[i].is_secret
                    && !confirm("Private project", "Show this project's details on screen?")
                {
                    return;
                }
                self.open_detail(ctx, i, engine)
            }
            Action::Star => {
                self.lib.projects[i].is_favorite ^= true;
                self.changed()
            }
            Action::Hide => {
                self.lib.projects[i].is_secret ^= true;
                self.changed()
            }
        }
    }
    pub fn home(&mut self, ui: &mut Ui) {
        let t = self.t;
        if self.lib.projects.is_empty() && self.lib.engines.is_empty() {
            ui.add_space(72.);
            ui.vertical_centered(|ui| {
                let (b, _) = ui.allocate_exact_size(vec2(72., 72.), Sense::hover());
                ui.painter().rect_filled(b, 18, t.active);
                icon(ui.painter(), b.center(), "\u{e8b7}", 32., t.text);
                ui.add_space(8.);
                ui.label(bold("Welcome to EPL", 32.));
                caption(
                    ui,
                    t,
                    "Choose where to look for Unreal Engine and Unity projects.",
                );
                caption(
                    ui,
                    t,
                    "You can also add custom applications and file types.",
                );
                ui.add_space(10.);
                if self.scanning.is_some() {
                    ui.label(bold("Scanning your library…", 17.));
                } else {
                    if ui
                        .add_sized([206., 46.], primary("Scan your PC", t.blue))
                        .clicked()
                    {
                        self.open_scan(false)
                    }
                    if ui
                        .add_sized([206., 40.], Button::new("Import an existing library"))
                        .clicked()
                    {
                        self.import()
                    }
                }
            });
            return;
        }
        ui.columns(3, |cols| {
            for (i, (label, n)) in [
                ("Total Projects", self.lib.projects.len()),
                ("Installed Engines", self.lib.engines.len()),
                ("Active Plugins", self.lib.plugins.len() + 2),
            ]
            .into_iter()
            .enumerate()
            {
                section(&mut cols[i], t, |ui| {
                    caption(ui, t, label);
                    ui.label(bold(n.to_string(), 32.));
                });
            }
        });
        ui.add_space(12.);
        ui.label(bold("Jump back in", 21.));
        if self.recents.is_empty() {
            caption(ui, t, "No recent public projects yet.");
        }
        let mut action = None;
        let mut x = 0.;
        let cols = if ui.available_width() >= 920. { 3 } else { 2 };
        let w = (ui.available_width() - (cols - 1) as f32 * 12.) / cols as f32;
        let mut y = 0.;
        for (idx, &i) in self.recents.iter().enumerate() {
            if idx % cols == 0 {
                let (b, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), CARD_H), Sense::hover());
                x = b.left();
                y = b.top();
            }
            if let Some(a) = card(
                ui,
                t,
                &mut self.images,
                r(x, y, w, CARD_H),
                &self.lib.projects[i],
                false,
            ) {
                action = Some((i, a))
            }
            x += w + 12.;
        }
        if let Some((i, a)) = action {
            self.action(ui.ctx(), i, false, a)
        }
        ui.add_space(12.);
        ui.label(bold("Library", 21.));
        for (id, name) in self.lib.types() {
            ui.horizontal(|ui| {
                let projects = self
                    .lib
                    .projects
                    .iter()
                    .filter(|p| p.owning_plugin_id == id)
                    .count();
                let engines = self
                    .lib
                    .engines
                    .iter()
                    .filter(|p| p.owning_plugin_id == id)
                    .count();
                if ui
                    .add_sized([245., 38.], Button::new(name).truncate())
                    .clicked()
                {
                    self.navigate(Page::Grid(id.clone(), false))
                }
                caption(ui, t, format!("{projects} projects"));
                if ui.link(format!("{engines} versions")).clicked() {
                    self.navigate(Page::Grid(id, true))
                }
            });
        }
    }
    pub fn detail(&mut self, ui: &mut Ui, i: usize, engine: bool) {
        let Some(item) = self.lib.list(engine).get(i).cloned() else {
            self.navigate(Page::Home);
            return;
        };
        let t = self.t;
        section(ui, t, |ui| {
            ui.horizontal_top(|ui| {
                let size = if ui.available_width() > 780. {
                    176.
                } else {
                    132.
                };
                let (area, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                self.images.paint(ui, area, &item, t);
                ui.add_space(12.);
                ui.vertical(|ui| {
                    ui.label(bold(&item.name, 26.));
                    if !engine {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold(&item.engine_version, 16.));
                            if item.linked.is_some() {
                                ui.colored_label(t.green, "Installed");
                            } else {
                                ui.colored_label(t.red, "No linked engine");
                            }
                        });
                        caption(
                            ui,
                            t,
                            format!(
                                "Last opened {}     •     Created {}",
                                date(&item.raw_last_opened),
                                date(&item.raw_date_created)
                            ),
                        );
                    }
                    ui.label(RichText::new(format!("Folder size   {}", self.size)).color(t.mid));
                    ui.add(
                        Label::new(RichText::new(&item.full_path).color(t.dim))
                            .selectable(true)
                            .wrap(),
                    );
                });
            });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(primary(
                        if engine {
                            "Launch editor"
                        } else {
                            "Launch project"
                        },
                        t.blue,
                    ))
                    .clicked()
                {
                    let linked = if engine {
                        Some(&item)
                    } else {
                        item.linked.and_then(|j| self.lib.engines.get(j))
                    };
                    let target = linked.and_then(|e| exe_path(&self.lib, e));
                    let approved = target.as_ref().is_none_or(|exe| {
                        confirm(
                            "Launch editor?",
                            &format!(
                                "Open this editor only if you trust its location.\n\n{}",
                                exe.display()
                            ),
                        )
                    });
                    if approved {
                        match platform::launch(&self.lib, &item, engine) {
                            Ok(()) => {
                                if !engine {
                                    self.lib.projects[i].raw_last_opened = stamp(SystemTime::now());
                                    self.changed()
                                }
                                self.message = Some("Launch requested.".into());
                            }
                            Err(e) => self.message = Some(format!("Could not launch. {e:#}")),
                        }
                    }
                }
                if ui.button("Open folder").clicked() {
                    self.feedback(platform::browse(item.folder()));
                }
                if let Some(j) = item.linked
                    && ui.button("Open linked engine").clicked()
                {
                    self.feedback(platform::browse(self.lib.engines[j].folder()));
                }
                if ui.button("Copy path").clicked() {
                    ui.ctx().copy_text(item.full_path.clone())
                }
            });
        });
        if !engine {
            section(ui, t, |ui| {
                ui.label(bold("Project settings", 17.));
                ui.horizontal_wrapped(|ui| {
                    let mut fav = item.is_favorite;
                    let mut hidden = item.is_secret;
                    if ui.checkbox(&mut fav, "Favourite").changed() {
                        self.action(ui.ctx(), i, false, Action::Star)
                    }
                    if ui
                        .checkbox(&mut hidden, "Private")
                        .on_hover_text("Mask this card and hide it from recent projects")
                        .changed()
                    {
                        self.action(ui.ctx(), i, false, Action::Hide)
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Editor");
                    let mut value = item.editor_choice.clone();
                    let automatic = if value.is_empty() {
                        item.linked
                            .map(|e| format!("Automatic · {}", self.lib.engines[e].name))
                            .unwrap_or_else(|| "Automatic".into())
                    } else {
                        value.clone()
                    };
                    ComboBox::from_id_salt("link")
                        .width(ui.available_width().min(570.))
                        .selected_text(automatic)
                        .truncate()
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut value, String::new(), "Automatic");
                            for e in self
                                .lib
                                .engines
                                .iter()
                                .filter(|e| e.owning_plugin_id == item.owning_plugin_id)
                            {
                                ui.selectable_value(
                                    &mut value,
                                    e.full_path.clone(),
                                    format!("{}  ·  {}", e.name, e.full_path),
                                );
                            }
                        });
                    if value != item.editor_choice {
                        self.lib.projects[i].editor_choice = value;
                        self.lib.relink();
                        self.changed()
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Tags");
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.tags)
                            .margin(Margin::symmetric(10, 8))
                            .desired_width(ui.available_width() - 6.)
                            .hint_text("Multiplayer, Shooter"),
                    );
                    if resp.changed() {
                        self.lib.projects[i].tags = clean_tags(&self.tags);
                        self.changed();
                    }
                });
            });
        }
        ui.horizontal_wrapped(|ui|{
            if ui.button("Remove from library").clicked() && confirm("Remove listing?","Only the saved listing will be removed. Files will stay on disk."){
                self.remove(i,engine);return
            }
            if !engine && ui.add_enabled(self.scanning.is_none(),Button::new(RichText::new("Move to Recycle Bin").color(t.red))).clicked(){
                let cache=self.store.dir();
                let result=(||->anyhow::Result<()>{
                    let target=platform::recycle_target(&self.lib,i,&cache)?;
                    let kind=if target.is_dir(){"the entire project folder and all of its contents"}else{"this project file"};
                    if confirm("Move to Recycle Bin?",&format!("Move {kind} to the Recycle Bin?\n\n{}\n\nCancel if Windows warns that the item will be permanently deleted.",target.display()))
                        && target==platform::recycle_target(&self.lib,i,&cache)?{
                        platform::recycle(&target)?;self.remove(i,false);
                    }
                    Ok(())
                })();
                self.feedback(result);
            }
        });
    }
    fn remove(&mut self, i: usize, engine: bool) {
        let mut next = self.lib.clone();
        if engine {
            next.engines.remove(i);
        } else {
            next.projects.remove(i);
        }
        if self.commit(next) {
            self.back()
        }
    }
}
