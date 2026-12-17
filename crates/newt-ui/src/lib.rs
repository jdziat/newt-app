//! Bevy + `bevy-ui` desktop interface for Newt.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_ui_app::kit::button::{Button, Kind};
use bevy_ui_app::kit::surface;
use bevy_ui_app::{BevyUiPlugin, BevyUiSet, ChromeMode, UiContext, UiPass, egui};
use newt_engine::{Engine, HardwareInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Models,
    Chat,
    Discover,
    Doctor,
    Ops,
}

impl View {
    pub const ALL: [View; 5] = [
        View::Models,
        View::Chat,
        View::Discover,
        View::Doctor,
        View::Ops,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            View::Models => "Models",
            View::Chat => "Chat",
            View::Discover => "Discover",
            View::Doctor => "Doctor",
            View::Ops => "Ops",
        }
    }
}

#[derive(Resource)]
pub struct AppState {
    pub active_view: View,
    pub engine: Arc<dyn Engine>,
    pub hardware: Option<HardwareInfo>,
    pub status_line: String,
}

impl AppState {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        let hardware = engine.detect_hardware().ok();
        let status_line = format!("Backend: {}", engine.backend_label());
        Self {
            active_view: View::Models,
            engine,
            hardware,
            status_line,
        }
    }
}

pub struct NewtUiPlugin {
    engine: Arc<dyn Engine>,
}

impl NewtUiPlugin {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        Self { engine }
    }
}

impl Plugin for NewtUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            BevyUiPlugin::new("newt")
                .title(Some("Newt"))
                .chrome(ChromeMode::Unified)
                .persist(true),
        )
        .insert_resource(AppState::new(Arc::clone(&self.engine)))
        .add_systems(UiPass, draw_ui.after(BevyUiSet));
    }
}

/// Returns the configured Bevy `WindowPlugin` matching `NewtUiPlugin`'s unified chrome.
pub fn window_plugin() -> WindowPlugin {
    bevy_ui_app::window_plugin_for("Newt", ChromeMode::Unified)
}

fn draw_ui(mut ui: UiContext, mut state: ResMut<AppState>) {
    let Some(cx) = ui.get() else { return };
    let (t, m) = (cx.tokens, cx.motion);
    let ctx = cx.ctx;

    egui::TopBottomPanel::top("newt-topbar")
        .frame(
            egui::Frame::NONE
                .fill(surface::ground_color(t))
                .inner_margin(egui::Margin::symmetric(12, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for view in View::ALL {
                    let kind = if state.active_view == view {
                        Kind::Primary
                    } else {
                        Kind::Ghost
                    };
                    if Button::new(kind, view.label()).show(ui, t, m).clicked() {
                        state.active_view = view;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(&state.status_line);
                });
            });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(surface::ground_color(t))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.heading(format!("Newt — {}", state.active_view.label()));
            ui.add_space(8.0);
            if let Some(hw) = &state.hardware {
                ui.label(format!(
                    "OS: {} ({}) | Backend: {} | Devices: {}",
                    hw.os_name,
                    hw.arch_name,
                    hw.backend_summary,
                    hw.devices.len()
                ));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use newt_engine::MockEngine;

    #[test]
    fn initial_state_loads_mock_hardware() {
        let state = AppState::new(Arc::new(MockEngine));
        assert_eq!(state.active_view, View::Models);
        assert!(state.hardware.is_some());
    }
}
