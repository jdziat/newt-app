pub mod chat;
pub mod discover;
pub mod doctor;
pub mod models;
pub mod ops;

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::egui::{self, CornerRadius, Rect, Sense, Ui, Vec2};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::pane::rgb;
use newt_engine::FitVerdict;

pub fn fit_chip(ui: &mut Ui, t: &Tokens, verdict: FitVerdict) {
    let kind = match verdict {
        FitVerdict::FitsGpu => ChipKind::Done,
        FitVerdict::PartialOffload => ChipKind::Working,
        FitVerdict::CpuOnly => ChipKind::Idle,
        FitVerdict::WontFit | FitVerdict::BrokenGguf => ChipKind::Blocked,
    };
    chip(ui, t, kind, verdict.badge());
}

/// Draws a clean token-styled horizontal progress / usage bar (`0.0..=1.0`).
pub fn meter_bar(ui: &mut Ui, t: &Tokens, fraction: f32, accent: [u8; 3], width: f32) {
    let frac = fraction.clamp(0.0_f32, 1.0_f32);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0_f32), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), rgb(t.input));
    if frac > 0.0_f32 {
        let fill_rect =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(3), rgb(accent));
    }
}

/// Styled card container matching `bevy-ui`'s elevated pane tokens.
pub fn section_card(ui: &mut Ui, t: &Tokens, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(rgb(t.panel_top))
        .stroke(egui::Stroke::new(1.0_f32, rgb(t.border)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add_contents);
}
