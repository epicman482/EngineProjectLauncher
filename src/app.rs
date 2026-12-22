use crate::design::Theme;
use crate::{
    design::*,
    forms::ScanForm,
    model::*,
    motion::{self, Intro, Pose, Slide, Transition, Welcome},
    platform,
    scan::{self, Batch, DriveStats, Scan, ScanEvent, Worker},
    scan_card::{self, ScanCard},
    store::Store,
    update,
};
use anyhow::Result;
use egui::*;
use std::{
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Home,
    Grid(String, bool),
    Detail(usize, bool),
    Scan,
    Settings,
}
pub struct Launcher {
    pub store: Store,
    pub lib: Catalog,
    pub t: Theme,
    pub images: Images,
    pub page: Page,
    pub history: Vec<Page>,
    pub message: Option<String>,
    pub pending_save: Option<Instant>,
    pub filters: Filters,
    pub show_filters: bool,
    pub results: Vec<usize>,
    pub needs_filter: bool,
    pub reset_scroll: bool,
    pub counts: (usize, usize),
    pub recents: Vec<usize>,
    pub search_focus: bool,
    pub form: ScanForm,
    pub scanning: Option<(Scan, Worker<Batch, ScanEvent>)>,
    pub progress: ScanCard,
    pub size_task: Option<Worker<String>>,
    pub size: String,
    pub tags: String,
    pub settings_tab: usize,
    pub autorun: bool,
    pub updater: update::Updater,
    pub(crate) startup: Option<Welcome>,
    pub(crate) welcome_prompt_open: bool,
    body_motion: Transition,
    side_motion: Transition,
    previous_menu: (bool, bool),
}
pub fn confirm(title: &str, body: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title(title)
        .set_description(body)
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}
impl Launcher {
    pub fn new(ctx: &Context, store: Store, lib: Catalog, notice: Option<String>) -> Self {
        fonts(ctx);
        let t = Theme::new(store.settings.is_dark_mode);
        t.apply(ctx, store.settings.is_dark_mode);
        if !platform::animations_enabled() {
            ctx.style_mut(|style| style.animation_time = 0.);
        }
        let first = store.first_run
            && lib.projects.is_empty()
            && lib.engines.is_empty()
            && lib.plugins.is_empty();
        let mut app = Self {
            t,
            lib,
            images: Images::new(ctx),
            page: Page::Home,
            history: vec![],
            message: notice,
            pending_save: None,
            filters: Filters::default(),
            show_filters: false,
            results: vec![],
            needs_filter: true,
            reset_scroll: true,
            counts: (0, 0),
            recents: vec![],
            search_focus: false,
            form: ScanForm::default(),
            scanning: None,
            progress: ScanCard::default(),
            size_task: None,
            size: String::new(),
            tags: String::new(),
            settings_tab: 0,
            autorun: platform::startup(),
            updater: update::Updater::default(),
            startup: Some(Welcome::default()),
            welcome_prompt_open: false,
            body_motion: Transition::default(),
            side_motion: Transition::default(),
            previous_menu: (false, false),
            store,
        };
        app.refresh();
        if first {
            app.start_welcome();
        }
        app
    }
    pub(crate) fn start_welcome(&mut self) {
        if self.scanning.is_some() {
            return;
        }
        self.navigate(Page::Home);
        self.form = ScanForm::new(false);
        self.body_motion = Transition::default();
        self.side_motion = Transition::default();
        self.previous_menu = (false, false);
        self.startup = Some(Welcome::default());
        self.welcome_prompt_open = true;
    }
    pub fn feedback(&mut self, res: Result<()>) {
        if let Err(e) = res {
            self.message = Some(format!("{e:#}"));
        }
    }
    pub fn refresh(&mut self) {
        self.needs_filter = true;
        let mut recent: Vec<_> = self
            .lib
            .projects
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.is_secret)
            .map(|(i, _)| i)
            .collect();
        let items = &self.lib.projects;
        let cmp = |a: &usize, b: &usize| items[*b].raw_last_opened.cmp(&items[*a].raw_last_opened);
        if recent.len() > 3 {
            recent.select_nth_unstable_by(3, cmp);
            recent.truncate(3)
        }
        recent.sort_by(cmp);
        self.recents = recent;
    }
    pub fn changed(&mut self) {
        self.refresh();
        self.pending_save = Some(Instant::now());
    }
    pub fn flush(&mut self) -> bool {
        if self.pending_save.is_none() {
            return true;
        }
        match self.store.save(&self.lib) {
            Ok(()) => {
                self.pending_save = None;
                true
            }
            Err(e) => {
                self.message = Some(format!("Changes are unsaved. {e:#}"));
                self.pending_save = Some(Instant::now() + Duration::from_secs(4));
                false
            }
        }
    }
    pub fn save_settings(&mut self) {
        self.feedback(self.store.save_settings());
    }
    pub fn navigate(&mut self, new: Page) {
        if self.page != new {
            self.body_motion.begin(match new {
                Page::Detail(..) => Slide::Detail,
                Page::Settings => Slide::Settings,
                _ => Slide::Tab,
            });
        } else if matches!(new, Page::Home | Page::Grid(..)) {
            return;
        }
        self.show_filters = false;
        self.needs_filter = true;
        if !matches!(new, Page::Settings | Page::Scan) {
            self.size_task = None;
        }
        if matches!(new, Page::Home | Page::Grid(..)) {
            self.history.clear();
            self.filters = Filters::default();
            self.reset_scroll = true;
        } else if self.page != new {
            self.history.push(self.page.clone());
        }
        self.page = new;
    }
    pub fn back(&mut self) {
        let destination = self.history.pop().unwrap_or(Page::Home);
        if self.page != Page::Home {
            self.body_motion.begin(
                if matches!(destination, Page::Home | Page::Grid(..)) || self.page == Page::Settings
                {
                    Slide::Tab
                } else {
                    Slide::Back
                },
            );
        }
        self.show_filters = false;
        self.needs_filter = true;
        self.page = destination;
        if !matches!(self.page, Page::Detail(..) | Page::Scan) {
            self.size_task = None;
        }
    }
    pub fn commit(&mut self, mut next: Catalog) -> bool {
        next.relink();
        match self.store.save(&next) {
            Ok(()) => {
                self.lib = next;
                self.pending_save = None;
                self.refresh();
                true
            }
            Err(e) => {
                self.message = Some(format!("Library unchanged. {e:#}"));
                false
            }
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if let Some(since) = self.pending_save {
            let delay =
                (since + Duration::from_millis(240)).saturating_duration_since(Instant::now());
            if delay.is_zero() {
                if !self.flush() {
                    ctx.request_repaint_after(Duration::from_secs(5))
                }
            } else {
                ctx.request_repaint_after(delay)
            }
        }
        if let Some(task) = &self.size_task {
            if let Some(msg) = task.status.try_iter().last() {
                self.size = msg
            }
            match task.rx.try_recv() {
                Ok(result) => {
                    self.size = result.unwrap_or_else(|e| format!("Unavailable ({e})"));
                    self.size_task = None
                }
                Err(TryRecvError::Disconnected) => {
                    self.size = "Unavailable".into();
                    self.size_task = None
                }
                _ => (),
            }
        }
        if let Some((_, task)) = &self.scanning {
            let now = ctx.input(|i| i.time);
            for event in task.status.try_iter() {
                self.progress.update(event, now);
            }
            let end = match task.rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("Scan worker stopped.")))
                }
                _ => None,
            };
            if let Some(result) = end {
                let (plan, task) = self.scanning.take().unwrap();
                if task.cancelled() {
                    self.message = Some("Scan cancelled. Your library is unchanged.".into())
                } else {
                    match result {
                        Err(e) => self.message = Some(format!("Scan stopped. {e:#}")),
                        Ok(batch) => {
                            let total = DriveStats::snapshot(&batch, 100);
                            let mut msg = format!(
                                "Found {} projects and {} editors in {} folders.",
                                batch.found.projects.len(),
                                batch.found.engines.len(),
                                batch.dirs
                            );
                            if batch.skipped > 0 {
                                msg.push_str(&format!(
                                    " {} inaccessible or linked locations skipped.",
                                    batch.skipped
                                ));
                            }
                            let mut next = self.lib.clone();
                            plan.merge(&mut next, batch);
                            if self.commit(next) {
                                self.progress.complete(total, now);
                                self.message = Some(msg);
                                self.reset_scroll = true;
                                // A rescan can reorder indices. Never keep an old detail selection.
                                self.history.retain(|p| !matches!(p, Page::Detail(..)));
                                self.size_task = None;
                                if matches!(self.page, Page::Detail(..)) {
                                    self.back()
                                }
                            }
                        }
                    }
                }
                ctx.request_repaint()
            }
        }
        self.updater.poll(ctx);
    }
    fn sidebar(&mut self, ui: &mut Ui, intro: Intro) {
        let t = self.t;
        ui.add_space(1.);
        ui.label(bold("Engine Project Launcher", 15.5));
        ui.add_space(12.);
        let menu = (self.show_filters, self.page == Page::Settings);
        if self.previous_menu != menu {
            self.side_motion.begin(Slide::Sidebar);
            self.previous_menu = menu;
        }
        let pose = self.side_motion.sample(ui.ctx());
        let busy = self.scanning.is_some();
        let show_card = busy || self.progress.showing_result(ui.ctx());
        let bounds = ui.available_rect_before_wrap();
        let height = if show_card { scan_card::HEIGHT } else { 42. };
        let footer = r(
            bounds.left(),
            bounds.bottom() - height,
            bounds.width(),
            height,
        );
        let mut nav_bounds = bounds;
        nav_bounds.max.y = footer.top() - if show_card { 12. } else { 24. };
        let mut menu_ui = Pose::STILL.child(ui, nav_bounds);
        menu_ui.multiply_opacity(intro.content_alpha());
        let nav_scroll = ScrollArea::vertical()
            .id_salt(("nav", menu))
            .max_height(nav_bounds.height())
            .auto_shrink([false, false])
            .show(&mut menu_ui, |ui| {
                pose.contents(ui, |ui| {
                    if self.page == Page::Settings {
                        if nav(ui, t, "Back", "\u{e72b}", false, false, intro) {
                            self.back();
                        }
                        ui.add_space(6.);
                        ui.separator();
                        for (i, (title, symbol)) in [
                            ("General", "\u{e713}"),
                            ("Appearance", "\u{e790}"),
                            ("Updates", "\u{e895}"),
                        ]
                        .iter()
                        .enumerate()
                        {
                            if nav(ui, t, title, symbol, self.settings_tab == i, false, intro)
                                && self.settings_tab != i
                            {
                                self.settings_tab = i;
                                self.body_motion.begin(Slide::Tab);
                            }
                        }
                    } else if self.show_filters {
                        self.filter_panel(ui);
                    } else {
                        ui.add_space(18.);
                        if nav(
                            ui,
                            t,
                            "Home Dashboard",
                            "\u{e80f}",
                            self.page == Page::Home,
                            false,
                            intro,
                        ) {
                            self.navigate(Page::Home)
                        }
                        ui.separator();
                        for (id, title) in self.lib.types() {
                            ui.add_space(3.);
                            ui.add(Label::new(bold(title, 15.)).truncate());
                            for (engines, label, symbol) in [
                                (false, "Projects", "\u{e8b7}"),
                                (true, "Versions", "\u{e81e}"),
                            ] {
                                let page = Page::Grid(id.clone(), engines);
                                if nav(ui, t, label, symbol, self.page == page, false, intro) {
                                    self.navigate(page);
                                }
                            }
                        }
                        if !busy {
                            ui.add_space(5.);
                            if nav(
                                ui,
                                t,
                                "Add User Projects",
                                "\u{e710}",
                                self.page == Page::Scan && self.form.targeted,
                                false,
                                intro,
                            ) {
                                self.open_scan(true)
                            }
                        }
                    }
                })
            });
        if show_card {
            if nav_scroll.content_size.y
                > nav_scroll.state.offset.y + nav_scroll.inner_rect.height() + 1.
            {
                fade_menu_edge(ui.painter(), nav_scroll.inner_rect, t.root);
            }
            let stopping = self
                .scanning
                .as_ref()
                .is_some_and(|(_, task)| task.cancelled());
            if self.progress.show(ui, footer, t, stopping)
                && let Some((_, task)) = &self.scanning
            {
                task.stop();
                ui.ctx().request_repaint();
            }
        } else if !matches!(self.page, Page::Settings | Page::Scan) && !self.show_filters {
            let mut button = pose.child(ui, footer);
            if nav(
                &mut button,
                t,
                "Deep Scan (All)",
                "\u{e8fe}",
                false,
                true,
                intro,
            ) {
                self.open_scan(false)
            }
        }
    }
    fn shell(&mut self, ctx: &Context) {
        self.poll(ctx);
        let welcome = self.welcome_prompt_open;
        let intro = self.startup.as_mut().map_or(Intro::DONE, |w| w.frame(ctx));
        if intro.settled() {
            self.startup = None;
        }
        let locked = welcome || self.startup.is_some();
        let t = self.t;
        if intro.assembling(ctx, t) {
            return;
        }
        if !locked && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.show_filters {
                self.show_filters = false
            } else if !ctx.wants_keyboard_input() {
                self.back()
            }
        }
        if matches!(self.page, Page::Grid(..))
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F))
        {
            self.search_focus = true;
        }
        SidePanel::left("main")
            .exact_width(motion::SIDEBAR)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(t.root)
                    .inner_margin(Margin::symmetric(14, 17)),
            )
            .show(ctx, |ui| {
                if locked {
                    ui.disable();
                    ui.set_opacity(1.);
                }
                self.sidebar(ui, intro)
            });
        CentralPanel::default()
            .frame(Frame::new().fill(t.root))
            .show(ctx, |ui| {
                if locked {
                    ui.disable();
                    ui.set_opacity(1.);
                }
                let bounds = ui.max_rect();
                let corner = CornerRadius {
                    nw: motion::RADIUS,
                    ..Default::default()
                };
                ui.painter().rect_filled(
                    r(
                        bounds.left(),
                        motion::TOP,
                        bounds.width(),
                        bounds.height() - motion::TOP,
                    ),
                    corner,
                    t.panel,
                );
                ui.painter().rect_filled(
                    r(bounds.left(), motion::TOP, bounds.width(), motion::HEADER),
                    corner,
                    t.header,
                );
                ui.multiply_opacity(intro.content_alpha());
                let gear = r(bounds.right() - 47., 4., 32., 32.);
                let button = region(ui, gear, "settings", "Settings");
                if button.hovered() || button.has_focus() {
                    ui.painter().rect_filled(gear, 7, t.hover);
                }
                icon(ui.painter(), gear.center(), "\u{e713}", 17., t.mid);
                if button.on_hover_text("Settings").clicked() {
                    if self.page == Page::Settings {
                        self.back()
                    } else {
                        self.navigate(Page::Settings)
                    }
                }
                let mut title = match &self.page {
                    Page::Home if welcome => "Welcome to EPL".to_string(),
                    Page::Home => "Dashboard".to_string(),
                    Page::Grid(id, e) => format!(
                        "{} {}",
                        self.lib.engine_name(id),
                        if *e { "Versions" } else { "Projects" }
                    ),
                    Page::Detail(_, e) => if *e {
                        "Engine details"
                    } else {
                        "Project details"
                    }
                    .into(),
                    Page::Scan => if self.form.targeted {
                        "Add user projects"
                    } else {
                        "Deep scan"
                    }
                    .into(),
                    Page::Settings => {
                        ["General settings", "Appearance", "Updates"][self.settings_tab].into()
                    }
                };
                let mut go_back = false;
                let mut left = bounds.left() + 24.;
                let mut right = bounds.right() - 24.;
                if matches!(self.page, Page::Detail(..) | Page::Scan) {
                    let back = r(left, 54., 36., 38.);
                    let btn = region(ui, back, "back", "Go back");
                    ui.painter().rect_filled(
                        back,
                        8,
                        if btn.hovered() || btn.has_focus() {
                            t.hover
                        } else {
                            t.tile
                        },
                    );
                    icon(ui.painter(), back.center(), "\u{e72b}", 16., t.text);
                    left += 51.;
                    go_back = btn.on_hover_text("Back").clicked();
                }
                if let Page::Grid(ref id, engines) = self.page {
                    if self.needs_filter {
                        self.counts = self
                            .lib
                            .list(engines)
                            .iter()
                            .filter(|item| item.owning_plugin_id == *id)
                            .fold((0, 0), |(a, b), item| {
                                (a + 1, b + usize::from(item.is_favorite))
                            });
                    }
                    if engines {
                        title = format!("{} Versions", self.lib.engine_name(id));
                    }
                    for (label, count) in [
                        (if engines { "" } else { "Favourites" }, self.counts.1),
                        (
                            if engines {
                                "Installed"
                            } else {
                                "Total Projects"
                            },
                            self.counts.0,
                        ),
                    ] {
                        if label.is_empty() {
                            continue;
                        }
                        let w = if label == "Total Projects" {
                            161.
                        } else {
                            131.
                        };
                        let area = r(right - w, 55., w, 36.);
                        ui.painter().rect_filled(area, 8, t.root);
                        ui.painter().text(
                            pos2(area.left() + 12., 73.),
                            Align2::LEFT_CENTER,
                            label,
                            font(13., "reg"),
                            t.mid,
                        );
                        ui.painter().text(
                            pos2(right - 12., 73.),
                            Align2::RIGHT_CENTER,
                            count,
                            font(16., "bold"),
                            t.text,
                        );
                        right -= w + 10.;
                    }
                }
                line(
                    ui.painter(),
                    pos2(left, 72.),
                    right - left,
                    &title,
                    font(27., "bold"),
                    t.text,
                );
                if welcome {
                    // Keep the empty dashboard and its duplicate scan button
                    // out of the way until the drive picker has closed.
                    return;
                }
                let mut y = 127.;
                if let Some(msg) = &self.message {
                    let rect = r(bounds.left() + 24., y, bounds.width() - 48., 38.);
                    ui.painter().rect_filled(rect, 8, t.active);
                    line(
                        ui.painter(),
                        pos2(rect.left() + 13., rect.center().y),
                        rect.width() - 51.,
                        msg,
                        font(14., "med"),
                        t.text,
                    );
                    icon(
                        ui.painter(),
                        pos2(rect.right() - 19., rect.center().y),
                        "\u{e711}",
                        13.,
                        t.text,
                    );
                    if region(ui, rect, "notice", "Dismiss")
                        .on_hover_text(msg)
                        .clicked()
                    {
                        self.message = None
                    }
                    y += 50.;
                }
                let area = r(
                    bounds.left() + 24.,
                    y,
                    bounds.width() - 48.,
                    bounds.height() - y - 20.,
                );
                let pose = self.body_motion.sample(ctx);
                let mut inner = Pose::STILL.child(ui, area);
                if let Page::Grid(id, engines) = self.page.clone() {
                    self.grid(&mut inner, &id, engines, pose);
                } else {
                    ScrollArea::vertical()
                        .id_salt(format!("{:?}-{}", self.page, self.settings_tab))
                        .auto_shrink([false, false])
                        .show(&mut inner, |ui| {
                            pose.contents(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.page.clone() {
                                    Page::Home => self.home(ui),
                                    Page::Detail(i, e) => self.detail(ui, i, e),
                                    Page::Scan => self.scan_form(ui),
                                    Page::Settings => self.settings(ui),
                                    _ => (),
                                }
                            })
                        });
                }
                if go_back {
                    self.back();
                    ctx.request_repaint();
                }
            });
        if welcome && let Some(progress) = intro.prompt() {
            self.welcome_prompt(ctx, progress);
            if !self.welcome_prompt_open {
                self.body_motion.begin(Slide::Tab);
            }
        }
    }
    pub fn open_detail(&mut self, ctx: &Context, i: usize, engine: bool) {
        let item = &self.lib.list(engine)[i];
        let path = item.folder().to_owned();
        self.tags = item.tags.join(", ");
        self.navigate(Page::Detail(i, engine));
        self.size = "Calculating…".into();
        self.size_task = Some(scan::worker(ctx, move |cancel, report| {
            scan::measure(&path, cancel, report)
        }));
    }
    #[cfg(test)]
    pub fn render_test(&mut self, ctx: &Context) {
        self.shell(ctx)
    }
}
impl eframe::App for Launcher {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.shell(ctx);
        if let Some(when) = self.pending_save {
            ctx.request_repaint_after(
                (when + Duration::from_millis(245)).saturating_duration_since(Instant::now()),
            );
        }
    }
    fn on_exit(&mut self) {
        if !self.flush() {
            rfd::MessageDialog::new()
                .set_title("Unsaved library")
                .set_description(self.message.as_deref().unwrap_or_default())
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
    }
}
