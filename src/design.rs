use crate::model::{Item, UE, UNITY, date};
use crate::motion::Intro;
use egui::*;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
};

pub fn font(s: f32, w: &str) -> FontId {
    FontId::new(s * 1.04, FontFamily::Name(w.into()))
}
pub fn bold(text: impl Into<String>, s: f32) -> RichText {
    RichText::new(text).font(font(s, "bold"))
}
pub fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let dir = std::path::PathBuf::from(
        std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
    )
    .join("Fonts");
    for (name, file) in [
        ("reg", "segoeui"),
        ("med", "seguisb"),
        ("bold", "segoeuib"),
        ("ico", "SegoeIcons"),
    ] {
        let mut list = defs.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(dir.join(format!("{file}.ttf"))).or_else(|_| {
            if name == "ico" {
                std::fs::read(dir.join("segmdl2.ttf"))
            } else {
                Err(std::io::ErrorKind::NotFound.into())
            }
        }) {
            defs.font_data
                .insert(name.into(), FontData::from_owned(data).into());
            list.insert(0, name.into());
        }
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    ctx.set_fonts(defs);
}
#[derive(Copy, Clone)]
pub struct Theme {
    pub root: Color32,
    pub panel: Color32,
    pub header: Color32,
    pub card: Color32,
    pub line: Color32,
    pub tile: Color32,
    pub text: Color32,
    pub mid: Color32,
    pub dim: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub red: Color32,
    pub gold: Color32,
    pub active: Color32,
    pub hover: Color32,
}
impl Theme {
    pub fn new(dark: bool) -> Self {
        let col = |d, l| c(if dark { d } else { l });
        Self {
            root: col(0x252526, 0xeaeaea),
            panel: col(0x1e1e1e, 0xf7f7f7),
            header: col(0x2d2d30, 0xe1e2e5),
            card: col(0x151516, 0xffffff),
            line: col(0x39393d, 0xd5d7db),
            tile: col(0x343436, 0xffffff),
            text: col(0xf7f7f9, 0x17191d),
            mid: col(0xc3c4ca, 0x444950),
            dim: col(0xa5a6af, 0x626670),
            blue: col(0x3479e6, 0x2563eb),
            green: col(0x6cd789, 0x258448),
            red: col(0xff8c82, 0xc0332e),
            gold: col(0xffcf4b, 0xe08a00),
            active: col(0x263957, 0xd9e8ff),
            hover: col(0x414145, 0xe3e9f4),
        }
    }
    pub fn apply(self, ctx: &Context, dark: bool) {
        let mut v = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.panel_fill = self.panel;
        v.window_fill = self.root;
        v.faint_bg_color = self.card;
        v.override_text_color = Some(self.text);
        v.extreme_bg_color = self.tile;
        v.selection.bg_fill = self.blue;
        v.selection.stroke.color = Color32::WHITE;
        v.widgets.inactive.weak_bg_fill = self.tile;
        v.widgets.inactive.bg_fill = self.tile;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.line);
        v.widgets.hovered.weak_bg_fill = self.hover;
        v.widgets.active.weak_bg_fill = self.active;
        v.widgets.noninteractive.bg_stroke.color = self.line;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(5)
        }
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.text_styles.insert(TextStyle::Body, font(15., "reg"));
            s.text_styles.insert(TextStyle::Button, font(14., "med"));
            s.text_styles.insert(TextStyle::Heading, font(24., "bold"));
            s.text_styles.insert(TextStyle::Small, font(12., "reg"));
            s.spacing.item_spacing = vec2(10., 10.);
            s.spacing.button_padding = vec2(14., 8.);
            s.spacing.interact_size = vec2(36., 32.);
            s.spacing.combo_width = 155.;
            s.spacing.scroll = style::ScrollStyle::solid();
            s.spacing.scroll.bar_width = 6.;
            s.spacing.scroll.bar_inner_margin = 6.;
            s.spacing.scroll.foreground_color = true;
        });
    }
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn line(p: &Painter, xy: Pos2, width: f32, title: &str, id: FontId, col: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), id, col);
    job.wrap.max_width = width.max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(xy - vec2(0., g.size().y * 0.5), g, col);
}
pub fn icon(p: &Painter, at: Pos2, mark: &str, size: f32, col: Color32) {
    p.text(at, Align2::CENTER_CENTER, mark, font(size, "ico"), col);
}
/// Fade scrolling entries into the fixed scan area without covering the scrollbar.
pub fn fade_menu_edge(p: &Painter, viewport: Rect, fill: Color32) {
    let mut fade = Mesh::default();
    let bottom = viewport.bottom() + 2.;
    for (y, color) in [
        (bottom - 26., Color32::TRANSPARENT),
        (bottom - 3., fill),
        (bottom, fill),
    ] {
        fade.colored_vertex(pos2(viewport.left(), y), color);
        fade.colored_vertex(pos2(viewport.right(), y), color);
    }
    for i in [0, 2] {
        fade.add_triangle(i, i + 1, i + 2);
        fade.add_triangle(i + 1, i + 2, i + 3);
    }
    p.add(fade);
}
pub fn primary(label: &str, col: Color32) -> Button<'static> {
    Button::new(bold(label, 14.).color(Color32::WHITE))
        .fill(col)
        .min_size(vec2(0., 39.))
        .corner_radius(8)
}
pub fn region(ui: &Ui, rect: Rect, salt: impl std::hash::Hash, title: &str) -> Response {
    let response = ui
        .interact(rect, ui.make_persistent_id(salt), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    response
}
pub fn nav(
    ui: &mut Ui,
    t: Theme,
    title: &str,
    symbol: &str,
    active: bool,
    primary: bool,
    intro: Intro,
) -> bool {
    let (b, response) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), active, title));
    let hot = response.hovered() || response.has_focus();
    let progress = intro.button(b.top(), ui.ctx().content_rect().height());
    let b = b.translate(vec2(-46. * (1. - progress), 0.));
    let mut brush = ui.painter().clone();
    brush.multiply_opacity(progress);
    let p = &brush;
    let fill = if primary {
        if hot { c(0x4b90ff) } else { t.blue }
    } else if hot {
        t.hover
    } else if active {
        t.active
    } else {
        t.tile
    };
    p.rect_filled(b, 8, fill);
    if active {
        let y = b.top() - ui.max_rect().top();
        let y = if ui.style().animation_time > 0. {
            ui.ctx()
                .animate_value_with_time(ui.id().with("active-tab"), y, 0.165)
        } else {
            y
        };
        p.rect_filled(
            r(b.left() + 1., ui.max_rect().top() + y + 10., 3., 22.),
            2,
            t.blue,
        );
    }
    if response.has_focus() {
        p.rect_stroke(b, 8, (1., t.blue), StrokeKind::Inside);
    }
    let col = if primary {
        Color32::WHITE
    } else if active {
        t.text
    } else {
        t.mid
    };
    icon(p, pos2(b.left() + 21., b.center().y), symbol, 15., col);
    line(
        p,
        pos2(b.left() + 38., b.center().y),
        b.width() - 45.,
        title,
        font(14.5, if active || primary { "bold" } else { "med" }),
        col,
    );
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
pub fn section(ui: &mut Ui, t: Theme, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(t.card)
        .stroke((1., t.line))
        .inner_margin(20)
        .corner_radius(13)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}
pub fn caption(ui: &mut Ui, t: Theme, msg: impl Into<String>) {
    ui.label(RichText::new(msg).color(t.dim).font(font(14., "reg")));
}
pub fn edit(ui: &mut Ui, buf: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(buf)
            .desired_width(f32::INFINITY)
            .hint_text(RichText::new(hint).color(ui.visuals().weak_text_color()))
            .margin(Margin::symmetric(11, 9)),
    )
}

fn image_data(raw: &[u8]) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(raw))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let img = reader
        .decode()
        .ok()?
        .resize_to_fill(200, 200, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([200, 200], &img))
}
pub struct Images {
    icons: HashMap<String, TextureHandle>,
    pending: HashSet<String>,
    send: Sender<String>,
    recv: Receiver<(String, Option<ColorImage>)>,
}
impl Images {
    pub fn new(ctx: &Context) -> Self {
        let mut icons = HashMap::new();
        for (name, data) in [
            ("ue5", include_bytes!("../assets/UE5.png").as_slice()),
            ("ue4", include_bytes!("../assets/UE4.jpg").as_slice()),
            ("unity", include_bytes!("../assets/Unity.png").as_slice()),
        ] {
            icons.insert(
                name.into(),
                ctx.load_texture(
                    name,
                    image_data(data).expect("bundled logo"),
                    TextureOptions::LINEAR,
                ),
            );
        }
        let (send, rx) = mpsc::channel::<String>();
        let (tx, recv) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(path) = rx.recv() {
                let data = std::fs::metadata(&path)
                    .ok()
                    .filter(|m| m.is_file() && m.len() < 24 * 1024 * 1024)
                    .and_then(|_| std::fs::read(&path).ok())
                    .and_then(|bytes| image_data(&bytes));
                if tx.send((path, data)).is_err() {
                    break;
                }
                ctx.request_repaint()
            }
        });
        Self {
            icons,
            pending: HashSet::new(),
            send,
            recv,
        }
    }
    pub fn reset(&mut self) {
        self.icons
            .retain(|k, _| matches!(k.as_str(), "ue5" | "ue4" | "unity"));
        self.pending.clear()
    }
    pub fn paint(&mut self, ui: &Ui, rect: Rect, item: &Item, t: Theme) {
        for (name, img) in self.recv.try_iter() {
            if let Some(data) = img {
                if self.icons.len() >= 67
                    && let Some(drop) = self
                        .icons
                        .keys()
                        .find(|k| Path::new(k).is_absolute())
                        .cloned()
                {
                    self.icons.remove(&drop);
                    self.pending.remove(&drop);
                }
                self.icons.insert(
                    name.clone(),
                    ui.ctx().load_texture(name, data, TextureOptions::LINEAR),
                );
            }
        }
        let k = match item.owning_plugin_id.as_str() {
            UE => {
                if item.version.starts_with("4.") || item.display_thumbnail.ends_with("UE4.jpg") {
                    "ue4"
                } else {
                    "ue5"
                }
            }
            UNITY => "unity",
            _ => item.display_thumbnail.as_str(),
        };
        if let Some(tex) = self.icons.get(k) {
            Image::new(tex).corner_radius(10).paint_at(ui, rect);
        } else {
            if Path::new(k).is_absolute() && self.pending.insert(k.into()) {
                let _ = self.send.send(k.into());
            }
            ui.painter().rect_filled(rect, 10, t.active);
            icon(
                ui.painter(),
                rect.center(),
                "\u{e8b7}",
                rect.width() * 0.34,
                t.text,
            );
        }
    }
}
#[derive(Copy, Clone, PartialEq)]
pub enum Action {
    Open,
    Star,
    Hide,
}
pub const CARD_H: f32 = 158.;
pub fn card(
    ui: &Ui,
    t: Theme,
    images: &mut Images,
    b: Rect,
    item: &Item,
    engine: bool,
) -> Option<Action> {
    let p = ui.painter();
    let id = (&item.full_path, &item.owning_plugin_id);
    let title = if item.is_secret {
        "Private project"
    } else {
        &item.name
    };
    let row = region(ui, b, (id, "card"), title);
    let hover = row.contains_pointer() || row.has_focus();
    let lift = if ui.style().animation_time > 0. {
        ui.ctx()
            .animate_bool_with_time(row.id.with("lift"), hover, 0.105)
            * 2.
    } else {
        0.
    };
    let b = b.translate(vec2(0., -lift));
    let (x, y, w, cy) = (b.left(), b.top(), b.width(), b.center().y);
    p.rect(
        b,
        15,
        t.card,
        (1., if hover { t.blue } else { t.line }),
        StrokeKind::Inside,
    );
    if item.is_secret {
        icon(p, b.center() - vec2(0., 17.), "\u{ed1a}", 23., t.dim);
        p.text(
            b.center() + vec2(0., 16.),
            Align2::CENTER_CENTER,
            title,
            font(15., "med"),
            t.dim,
        );
    } else {
        let size = if w >= 310. { 100. } else { 80. };
        images.paint(ui, r(x + 17., cy - size / 2., size, size), item, t);
        let left = x + 34. + size;
        let available = b.right() - left - 14.;
        line(
            p,
            pos2(left, cy - if engine { 14. } else { 28. }),
            available,
            title,
            font(18., "bold"),
            t.text,
        );
        if engine {
            line(
                p,
                pos2(left, cy + 14.),
                available,
                &item.full_path,
                font(12.5, "reg"),
                t.dim,
            )
        } else {
            let missing = item.linked.is_none();
            let avail = available - if missing { 67. } else { 24. };
            let id = font(14., "reg");
            let width = p
                .layout_no_wrap(item.engine_version.clone(), id.clone(), t.mid)
                .size()
                .x
                .min(avail);
            line(
                p,
                pos2(left, cy + 1.),
                avail,
                &item.engine_version,
                id,
                t.mid,
            );
            let x = left + width + 9.;
            if missing {
                let badge = r(x, cy - 9., 58., 21.);
                p.rect_filled(badge, 6, t.red.gamma_multiply(0.14));
                p.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    "Missing",
                    font(12., "med"),
                    t.red,
                );
            } else {
                p.add(Shape::line(
                    vec![
                        pos2(x, cy + 1.),
                        pos2(x + 4., cy + 5.),
                        pos2(x + 11., cy - 3.),
                    ],
                    Stroke::new(2.0_f32, t.green),
                ));
            }
            let last =
                if item.raw_last_opened.is_empty() || item.raw_last_opened.starts_with("0001") {
                    "Never opened".into()
                } else {
                    format!("Last opened {}", date(&item.raw_last_opened))
                };
            line(
                p,
                pos2(left, cy + 27.),
                available,
                &last,
                font(12., "reg"),
                t.dim,
            );
        }
    }
    if !engine {
        for (offset, action, symbol, checked, desc) in [
            (
                0.,
                Action::Star,
                if item.is_favorite {
                    "\u{e735}"
                } else {
                    "\u{e734}"
                },
                item.is_favorite,
                "Toggle favourite",
            ),
            (
                31.,
                Action::Hide,
                if item.is_secret {
                    "\u{ed1a}"
                } else {
                    "\u{e7b3}"
                },
                item.is_secret,
                "Toggle privacy",
            ),
        ] {
            let a = r(b.right() - 36. - offset, y + 6., 29., 29.);
            let hit = region(ui, a, (id, desc), desc);
            if hover
                || (checked && !(item.is_secret && action == Action::Hide))
                || hit.hovered()
                || hit.has_focus()
            {
                if hit.hovered() || hit.has_focus() {
                    p.rect_filled(a, 7, t.hover);
                }
                icon(
                    p,
                    a.center(),
                    symbol,
                    16.,
                    if action == Action::Star {
                        t.gold
                    } else {
                        t.mid
                    },
                );
            }
            if hit.on_hover_text(desc).clicked() {
                return Some(action);
            }
        }
    }
    row.clicked().then_some(Action::Open)
}
