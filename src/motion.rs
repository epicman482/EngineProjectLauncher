//! Short, event-driven transitions. Never advance an animation by counting frames.
use crate::design::{Theme, font, line, r};
use egui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Slide {
    Tab,
    Detail,
    Back,
    Settings,
    Sidebar,
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub offset: Vec2,
    pub opacity: f32,
}
impl Pose {
    pub const STILL: Self = Self {
        offset: Vec2::ZERO,
        opacity: 1.,
    };

    pub fn child(self, ui: &mut Ui, area: Rect) -> Ui {
        // Translate layout as well as paint, keeping pointer targets on the widgets.
        // The viewport and available size remain fixed throughout the slide.
        let mut inner = ui.new_child(
            UiBuilder::new()
                .max_rect(area.translate(self.offset))
                .layout(Layout::top_down(Align::Min)),
        );
        inner.set_clip_rect(ui.clip_rect().intersect(area.expand(2.)));
        inner.multiply_opacity(self.opacity);
        inner
    }

    /// Only move the contents of a scroll area. Its track, thumb, viewport
    /// and scroll range stay at the same coordinates for the entire slide.
    pub fn contents(self, ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
        let bounds = ui.max_rect().translate(self.offset);
        let mut content = ui.new_child(UiBuilder::new().max_rect(bounds));
        content.multiply_opacity(self.opacity);
        show(&mut content);
        ui.advance_cursor_after_rect(content.min_rect().translate(-self.offset));
    }
}

#[derive(Default)]
pub struct Transition {
    slide: Option<Slide>,
    start: Option<f64>,
}

impl Transition {
    pub fn begin(&mut self, slide: Slide) {
        self.slide = Some(slide);
        self.start = None;
    }

    pub fn sample(&mut self, ctx: &Context) -> Pose {
        let Some(slide) = self.slide else {
            return Pose::STILL;
        };
        let (offset, duration) = match slide {
            Slide::Tab => (vec2(16., 0.), 0.185),
            Slide::Detail => (vec2(24., 0.), 0.2),
            Slide::Back => (vec2(-14., 0.), 0.2),
            Slide::Settings => (vec2(0., 12.), 0.18),
            Slide::Sidebar => (vec2(-18., 0.), 0.16),
        };
        let now = ctx.input(|i| i.time);
        let t = (now - *self.start.get_or_insert(now)) as f32 / duration;
        if t >= 1. || ctx.style().animation_time == 0. {
            self.slide = None;
            return Pose::STILL;
        }
        ctx.request_repaint();
        Pose {
            offset: offset * (1. - ease(t)),
            opacity: 0.18 + 0.82 * ease(t / 0.72),
        }
    }
}

fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

pub const SIDEBAR: f32 = 220.;
pub const TOP: f32 = 40.;
pub const HEADER: f32 = 66.;
pub const RADIUS: u8 = 20;

#[derive(Default)]
pub struct Welcome {
    start: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct Intro(f32);

impl Welcome {
    pub fn frame(&mut self, ctx: &Context) -> Intro {
        let now = ctx.input(|i| i.time);
        let start = self.start.get_or_insert(now);
        let elapsed = (now - *start) as f32;
        if ctx.style().animation_time == 0.
            || (elapsed < Intro::PROMPT
                && ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Escape)
                        || i.consume_key(Modifiers::NONE, Key::Space)
                        || i.pointer.primary_clicked()
                }))
        {
            *start = now - 2.;
        }
        let intro = Intro((now - *start) as f32);
        if intro.0 < Intro::END {
            ctx.request_repaint();
        }
        intro
    }
}

impl Intro {
    const BUILD: f32 = 0.78;
    const PROMPT: f32 = 1.19;
    const END: f32 = 1.45;
    pub const DONE: Self = Self(Self::END);

    pub fn settled(self) -> bool {
        self.0 >= Self::END
    }

    pub fn content_alpha(self) -> f32 {
        ease((self.0 - Self::BUILD) / 0.28)
    }

    pub fn button(self, y: f32, height: f32) -> f32 {
        let order = ((y - 79.) / (height - 138.).max(1.)).clamp(0., 1.);
        ease((self.0 - Self::BUILD - order * 0.26) / 0.24)
    }

    pub fn prompt(self) -> Option<f32> {
        (self.0 >= Self::PROMPT).then(|| ease((self.0 - Self::PROMPT) / (Self::END - Self::PROMPT)))
    }

    // The blue leading edge runs up the sidebar, turns along the actual
    // rounded panel corner, then reveals the header as it crosses the window.
    pub fn assembling(self, ctx: &Context, t: Theme) -> bool {
        if self.0 >= Self::BUILD {
            return false;
        }
        CentralPanel::default()
            .frame(Frame::new().fill(t.panel))
            .show(ctx, |ui| {
                let p = ui.painter();
                let w = ui.max_rect().width();
                let h = ui.max_rect().height();
                let left = SIDEBAR * (ease(self.0 / 0.32) - 1.);
                p.rect_filled(r(left, 0., SIDEBAR, h), 0, t.root);
                line(
                    p,
                    pos2(left + 14., 28.),
                    SIDEBAR - 24.,
                    "Engine Project Launcher",
                    font(15.5, "bold"),
                    t.text,
                );
                if self.0 < 0.22 {
                    return;
                }
                let rad = RADIUS as f32;
                let vertical = h - TOP - rad;
                let arc = rad * std::f32::consts::FRAC_PI_2;
                let length = vertical + arc + w - SIDEBAR - rad;
                let point = |d: f32| {
                    if d < vertical {
                        pos2(left + SIDEBAR, h - d)
                    } else if d < vertical + arc {
                        let a = (d - vertical) / rad;
                        pos2(SIDEBAR + rad * (1. - a.cos()), TOP + rad * (1. - a.sin()))
                    } else {
                        pos2(SIDEBAR + rad + d - vertical - arc, TOP)
                    }
                };
                let progress = ((self.0 - 0.22) / (Self::BUILD - 0.22)).clamp(0., 1.);
                // Give the bend a few frames even on wide displays, where
                // a constant-speed sweep could skip the entire arc.
                let smooth = |x: f32| x * x * (3. - 2. * x);
                let travel = if progress < 0.41 {
                    vertical * smooth(progress / 0.41)
                } else if progress < 0.51 {
                    vertical + arc * (progress - 0.41) / 0.1
                } else {
                    vertical + arc + (length - vertical - arc) * smooth((progress - 0.51) / 0.49)
                };
                let tip = point(travel);
                if travel > vertical {
                    let reveal = p.with_clip_rect(r(SIDEBAR, 0., tip.x - SIDEBAR, TOP + HEADER));
                    reveal.rect_filled(r(SIDEBAR, 0., w - SIDEBAR, TOP + HEADER), 0, t.root);
                    reveal.rect_filled(
                        r(SIDEBAR, TOP, w - SIDEBAR, HEADER),
                        CornerRadius {
                            nw: RADIUS,
                            ..Default::default()
                        },
                        t.header,
                    );
                }
                let glow = (1. - progress.powi(6)).clamp(0., 1.);
                let trail: Vec<_> = (0..=60)
                    .map(|i| travel - i as f32 * 3.)
                    .take_while(|d| *d >= 0.)
                    .map(point)
                    .collect();
                for len in (6..=60).step_by(6) {
                    let path = trail[..len.min(trail.len())].to_vec();
                    p.add(Shape::line(
                        path.clone(),
                        (7., t.blue.gamma_multiply(0.032 * glow)),
                    ));
                    p.add(Shape::line(path, (2., t.blue.gamma_multiply(0.24 * glow))));
                }
                p.circle_filled(tip, 7., t.blue.gamma_multiply(0.27 * glow));
                p.circle_filled(tip, 3., t.blue.gamma_multiply(glow));
            });
        true
    }
}
