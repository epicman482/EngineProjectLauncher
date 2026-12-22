//! The drive being displayed changes on a timer, never in response to worker order.
use crate::{
    design::{Theme, font, icon, r, region},
    scan::{DriveStats, ScanEvent},
};
use egui::*;
use std::time::Duration;

pub const HEIGHT: f32 = 218.;
const HOLD: f64 = 4.;
const SLIDE: f64 = 0.32;

#[derive(Default)]
pub struct ScanCard {
    drives: Vec<(String, DriveStats)>,
    current: usize,
    switch_at: f64,
    outgoing: Option<(usize, f64, f32)>,
    completed_until: Option<f64>,
}

impl ScanCard {
    pub fn update(&mut self, event: ScanEvent, now: f64) {
        match event {
            ScanEvent::Drives(names) => {
                *self = Self {
                    drives: names
                        .into_iter()
                        .map(|name| (name, DriveStats::default()))
                        .collect(),
                    switch_at: now + HOLD,
                    ..Self::default()
                };
            }
            ScanEvent::Update(index, stats) => {
                if let Some(drive) = self.drives.get_mut(index) {
                    drive.1 = stats;
                }
            }
        }
    }

    pub fn complete(&mut self, total: DriveStats, now: f64) {
        let name = if self.drives.len() == 1 {
            self.drives[0].0.clone()
        } else {
            "All drives".into()
        };
        *self = Self {
            drives: vec![(name, total)],
            completed_until: Some(now + 1.6),
            ..Self::default()
        };
    }

    pub fn showing_result(&self, ctx: &Context) -> bool {
        let Some(end) = self.completed_until else {
            return false;
        };
        let left = end - ctx.input(|i| i.time);
        if left <= 0. {
            return false;
        }
        ctx.request_repaint_after(Duration::from_secs_f64(left));
        true
    }

    fn switch(&mut self, to: usize, direction: f32, now: f64) {
        if to != self.current {
            self.outgoing = Some((self.current, now, direction));
            self.current = to;
        }
        self.switch_at = now + HOLD;
    }

    fn advance(&mut self, now: f64) {
        if now < self.switch_at || self.drives.len() < 2 {
            return;
        }
        // Manual navigation includes completed and queued drives. During
        // automatic playback, prioritise the drives still being searched.
        let n = self.drives.len();
        let next = (1..=n)
            .map(|i| (self.current + i) % n)
            .find(|&i| matches!(self.drives[i].1.percent, Some(0..=99)))
            .unwrap_or(self.current);
        self.switch(next, 1., now);
    }

    fn motion(&mut self, ui: &Ui, now: f64, stopping: bool) -> (usize, f32, f32) {
        if let Some((old, start, dir)) = self.outgoing {
            let f = ((now - start) / SLIDE).clamp(0., 1.) as f32;
            if f < 1. && !stopping && ui.style().animation_time > 0. {
                ui.ctx().request_repaint();
                // Keep the entire number inside the card, even mid-slide.
                // Swap drives at the low point of the fade so digits never overlap.
                let (index, travel) = if f < 0.4 {
                    (old, -(f / 0.4).powi(2))
                } else {
                    (self.current, ((1. - f) / 0.6).powi(2))
                };
                return (index, travel * dir, 1. - travel.abs());
            }
            self.outgoing = None;
        }
        (self.current, 0., 1.)
    }

    /// Returns true only when the user asks to cancel an active scan.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, t: Theme, stopping: bool) -> bool {
        let now = ui.input(|i| i.time);
        let n = self.drives.len();
        let finished = self.completed_until.is_some();
        let p = ui.painter();
        p.rect(rect, 14, t.card, (1., t.line), StrokeKind::Inside);
        let inner = rect.shrink2(vec2(12., 0.));
        let y = rect.top();
        if n > 1 && !stopping {
            for (dir, x, glyph, desc) in [
                (-1, rect.left() + 8., "\u{e76b}", "Previous drive"),
                (1, rect.right() - 36., "\u{e76c}", "Next drive"),
            ] {
                let b = r(x, y + 8., 28., 30.);
                let response = region(ui, b, ("scan-drive", dir), desc);
                let hot = response.hovered() || response.has_focus();
                if hot {
                    p.rect_filled(b, 6, t.hover);
                }
                icon(p, b.center(), glyph, 13., if hot { t.text } else { t.mid });
                if response.on_hover_text(desc).clicked() {
                    let to = (self.current as i32 + dir).rem_euclid(n as i32) as usize;
                    self.switch(to, dir as f32, now);
                }
            }
            self.advance(now);
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64((self.switch_at - now).max(0.)));
        }

        let (index, travel, alpha) = self.motion(ui, now, stopping);
        {
            let (name, stats) = self
                .drives
                .get(index)
                .map_or(("Scan", DriveStats::default()), |(name, s)| {
                    (name.as_str(), *s)
                });
            let mut moving = p.with_clip_rect(rect.shrink(2.));
            moving.multiply_opacity(alpha);
            let title =
                moving.with_clip_rect(r(rect.left() + 37., y + 7., rect.width() - 74., 32.));
            title.text(
                pos2(rect.center().x + 17. * travel, y + 23.),
                Align2::CENTER_CENTER,
                name,
                font(17., "bold"),
                t.text,
            );
            let left = inner.left();
            let right = inner.right();
            let (status, accent) = match stats.percent {
                _ if stopping => ("Stopping", t.dim),
                Some(100) => ("Complete", t.green),
                Some(_) => ("Scanning", t.blue),
                None if n == 0 => ("Preparing", t.dim),
                None => ("Queued", t.dim),
            };
            let label = if n > 1 {
                format!("{status} · {}/{n}", index + 1)
            } else {
                status.into()
            };
            moving.text(
                pos2(left + 9. * travel, y + 53.),
                Align2::LEFT_CENTER,
                label,
                font(13., "med"),
                t.mid,
            );
            let pct = stats.percent.unwrap_or_default();
            let estimate = if pct > 0 && pct < 100 { "≈" } else { "" };
            moving.text(
                pos2(right + 9. * travel, y + 53.),
                Align2::RIGHT_CENTER,
                format!("{estimate}{pct}%"),
                font(15., "bold"),
                t.text,
            );
            let bar = r(left, y + 70., inner.width(), 6.);
            p.rect_filled(bar, 3, t.line);
            if pct > 0 {
                moving.rect_filled(
                    Rect::from_min_size(bar.min, vec2(bar.width() * pct as f32 / 100., 6.)),
                    3,
                    accent,
                );
            }
            for (i, (long, short, count)) in [
                ("Folders searched", "Folders", stats.folders),
                ("Projects found", "Projects", stats.projects),
                ("Editors found", "Editors", stats.editors),
            ]
            .into_iter()
            .enumerate()
            {
                let at = y + 97. + i as f32 * 24.;
                let value = number(count);
                let value = p.layout_no_wrap(value, font(14., "med"), t.text);
                let available = inner.width() - value.size().x - 6.;
                let label = p.layout_no_wrap(long.into(), font(13., "reg"), t.mid);
                let label = if label.size().x <= available {
                    label
                } else {
                    p.layout_no_wrap(short.into(), font(13., "reg"), t.mid)
                };
                let label_width = label.size().x;
                p.galley(pos2(left, at - label.size().y / 2.), label, t.mid);
                let slide = travel * (available - label_width + 4.).clamp(0., 9.);
                moving.galley(
                    pos2(right - value.size().x + slide, at - value.size().y / 2.),
                    value,
                    t.text,
                );
            }
        }
        if let Some((name, stats)) = self.drives.get(index) {
            let summary = ui.interact(
                r(inner.left(), y + 40., inner.width(), 119.),
                ui.make_persistent_id("scan-stats"),
                Sense::hover(),
            );
            summary.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::ProgressIndicator,
                    true,
                    format!(
                        "{name}, {}%, {} folders searched, {} projects found, {} editors found",
                        stats.percent.unwrap_or(0),
                        stats.folders,
                        stats.projects,
                        stats.editors
                    ),
                )
            });
            if matches!(stats.percent, Some(0..=99)) {
                summary.on_hover_text("Estimated from completed folder branches on this drive.");
            }
        }
        let button = r(inner.left(), y + 169., inner.width(), 36.);
        let desc = if finished {
            "Done"
        } else if stopping {
            "Stopping…"
        } else {
            "Stop scan"
        };
        let hit = region(ui, button, "stop-or-dismiss", desc);
        let hot = !stopping && (hit.hovered() || hit.has_focus());
        let color = if finished {
            t.green
        } else if stopping {
            t.dim
        } else {
            t.red
        };
        p.rect_filled(
            button,
            8,
            color.gamma_multiply(if hot { 0.26 } else { 0.115 }),
        );
        if hit.has_focus() {
            p.rect_stroke(button, 8, (1., color), StrokeKind::Inside);
        }
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            desc,
            font(14., "bold"),
            color,
        );
        if finished && hit.clicked() {
            self.completed_until = None;
            ui.ctx().request_repaint();
        }
        !finished && !stopping && hit.clicked()
    }
}

fn number(count: usize) -> String {
    if count >= 1_000_000_000 {
        return format!("{:.2e}", count as f64);
    }
    let mut text = count.to_string();
    for at in (1..text.len()).rev().skip(2).step_by(3) {
        text.insert(at, ',')
    }
    text
}
