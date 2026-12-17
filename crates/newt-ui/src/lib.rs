//! Bevy + `bevy-ui` desktop interface for Newt.

pub mod jobs;
pub mod palette;
pub mod state;
pub mod themes;
pub mod views;

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy_ui_app::dialogs::Outcome as FilePickOutcome;
use bevy_ui_app::kit::button::{Button, Kind};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::dialog::{Action as DialogAction, Dialog, Outcome as DialogOutcome, Tone};
use bevy_ui_app::kit::icons::Icon;
use bevy_ui_app::kit::palette::{Outcome as PaletteOutcome, Palette};
use bevy_ui_app::kit::pane::rgb;
use bevy_ui_app::kit::sheet::{Outcome as SheetOutcome, Sheet};
use bevy_ui_app::kit::sidebar;
use bevy_ui_app::kit::surface;
use bevy_ui_app::kit::toolbar::{self, Item, Toolbar};
use bevy_ui_app::{
    BevyUiPlugin, BevyUiSet, ChromeMode, UiContext, UiLayout, UiPass, UiSettings, UserThemes,
    WindowChrome, appearance, egui,
};
use newt_engine::{Engine, format_bytes};

use crate::palette::{PaletteAction, build_palette};
use crate::state::{AppState, FilePickPurpose, View};
use crate::views::fit_chip;

#[derive(Resource, Default)]
struct ThemesSeeded(bool);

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
        .init_resource::<ThemesSeeded>()
        .insert_resource(AppState::new(Arc::clone(&self.engine)))
        .add_systems(Startup, seed_themes_on_startup)
        .add_systems(UiPass, draw_ui.after(BevyUiSet));
    }
}

fn seed_themes_on_startup(themes_res: Res<UserThemes>, mut seeded: ResMut<ThemesSeeded>) {
    if !seeded.0 {
        seeded.0 = true;
        if let Some(dir) = &themes_res.dir {
            themes::seed_bundled_themes(dir);
        }
    }
}

/// Returns the configured Bevy `WindowPlugin` matching `NewtUiPlugin`'s unified chrome.
pub fn window_plugin() -> WindowPlugin {
    bevy_ui_app::window_plugin_for("Newt", ChromeMode::Unified)
}

#[allow(clippy::too_many_arguments)]
fn draw_ui(
    mut ui: UiContext,
    mut state: ResMut<AppState>,
    mut layout: ResMut<UiLayout>,
    mut window: ResMut<WindowChrome>,
    mut settings: ResMut<UiSettings>,
    themes_res: Res<UserThemes>,
    mut seeded: ResMut<ThemesSeeded>,
) {
    if !seeded.0 {
        seeded.0 = true;
        if let Some(dir) = &themes_res.dir {
            themes::seed_bundled_themes(dir);
        }
    }

    let Some(cx) = ui.get() else { return };
    let (t, m, look) = (cx.tokens, cx.motion, cx.look);
    let ctx = cx.ctx;
    let now = ctx.input(|i| i.time);

    // Drain background worker events & file pickers
    state.drain_worker_events(now);
    poll_file_picker(&mut state, now);

    // Keep reactive repaint smooth while streaming tokens, pulling files, or running jobs
    if state.has_active_work() {
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    // Global keyboard shortcuts
    handle_shortcuts(ctx, &mut state, &mut layout);

    // Top unified toolbar
    egui::TopBottomPanel::top("newt-toolbar")
        .frame(egui::Frame::NONE.fill(surface::ground_color(t)))
        .exact_height(toolbar::HEIGHT)
        .show(ctx, |ui| {
            let status_text = build_toolbar_status(&state);
            let out = bevy_ui_app::chrome::toolbar(
                ui,
                look,
                &mut window,
                m,
                Toolbar::new("newt")
                    .leading(vec![Item::icon(Icon::Sidebar, "Toggle sidebar")])
                    .title("Newt", Some(Icon::Play))
                    .status(&status_text)
                    .trailing(vec![
                        Item::action(Icon::Search, "Palette"),
                        Item::action(Icon::Sliders, "Appearance"),
                        Item::action(Icon::Gear, "Shortcuts"),
                    ]),
            );
            match out.pressed.as_deref() {
                Some("Toggle sidebar") => {
                    layout.sidebar("main", 252.0_f32).toggle();
                }
                Some("Palette") | Some("Status") => {
                    state.palette_open = !state.palette_open;
                    state.palette_query.clear();
                    state.palette_highlight = 0;
                }
                Some("Appearance") => {
                    state.appearance_open = !state.appearance_open;
                }
                Some("Shortcuts") => {
                    state.shortcuts_open = !state.shortcuts_open;
                }
                _ => {}
            }
        });

    // Collapsible left sidebar
    let window_w = ctx.content_rect().width();
    let shown = layout.sidebar("main", 252.0_f32).shown_width(window_w);
    if shown > 0.0_f32 {
        egui::SidePanel::left("newt-sidebar")
            .resizable(false)
            .exact_width(shown)
            .frame(
                egui::Frame::NONE
                    .fill(surface::ground_color(t))
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: 0,
                        top: 0,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                surface::region(ui, t, 10.0_f32, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            let mut view_idx = state.active_view.index();
                            if sidebar::icon_switcher(
                                ui,
                                t,
                                "newt-view-switcher",
                                &[
                                    (Icon::List, "Models"),
                                    (Icon::Play, "Chat"),
                                    (Icon::Search, "Discover"),
                                    (Icon::Broom, "Doctor"),
                                    (Icon::Network, "Ops"),
                                ],
                                &mut view_idx,
                            ) {
                                state.active_view = View::from_index(view_idx);
                            }

                            ui.add_space(10.0_f32);
                            for view in View::ALL {
                                let kind = if state.active_view == view {
                                    Kind::Primary
                                } else {
                                    Kind::Ghost
                                };
                                let label = format!("{}  {}", view.index() + 1, view.label());
                                if Button::new(kind, &label).show(ui, t, m).clicked() {
                                    state.active_view = view;
                                }
                            }

                            ui.add_space(12.0_f32);
                            sidebar::section_header(ui, t, "Loaded Model", None);
                            ui.add_space(4.0_f32);
                            if let Some(loaded) = &state.loaded_model_path {
                                let leaf = std::path::Path::new(loaded)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(loaded);
                                chip(ui, t, ChipKind::Done, leaf);
                            } else if state.loading_model_path.is_some() {
                                chip(ui, t, ChipKind::Working, "Loading...");
                            } else {
                                ui.label(egui::RichText::new("None loaded").color(rgb(t.text_dim)));
                            }

                            ui.add_space(12.0_f32);
                            sidebar::section_header(ui, t, "Server & Pulls", None);
                            ui.add_space(4.0_f32);
                            if let Some(srv) = &state.embedded_server {
                                chip(ui, t, ChipKind::Done, &format!(":{}", srv.port));
                            } else {
                                ui.label(
                                    egui::RichText::new("Server stopped").color(rgb(t.text_dim)),
                                );
                            }
                            if !state.pulls.is_empty() {
                                ui.add_space(4.0_f32);
                                chip(
                                    ui,
                                    t,
                                    ChipKind::Working,
                                    &format!("{} active pull(s)", state.pulls.len()),
                                );
                            }
                        });
                });
            });
    }

    // Main content surface
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(surface::ground_color(t))
                .inner_margin(egui::Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 8,
                }),
        )
        .show(ctx, |ui| {
            surface::region(ui, t, 10.0_f32, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| match state.active_view {
                        View::Models => views::models::draw(ui, t, m, &mut state, now),
                        View::Chat => views::chat::draw(ui, t, m, &mut state, now),
                        View::Discover => views::discover::draw(ui, t, m, &mut state),
                        View::Doctor => views::doctor::draw(ui, t, m, &mut state),
                        View::Ops => views::ops::draw(ui, t, m, &mut state, now),
                    });
            });
        });

    // Slide-over Sheet: Appearance & Themes
    if state.appearance_open {
        let mut s = settings.0.clone();
        let out = Sheet::new("newt-appearance", "Appearance").show(ctx, t, |ui, _ring| {
            if appearance::panel(ui, t, m, &mut s, &themes_res.set) {
                settings.0 = s.clone();
            }
            if let Some(dir) = &themes_res.dir {
                ui.add_space(8.0_f32);
                ui.label(
                    egui::RichText::new(format!("Theme folder: {}", dir.display()))
                        .color(rgb(t.text_dim)),
                );
            }
        });
        if out == SheetOutcome::Closed {
            state.appearance_open = false;
        }
    }

    // Slide-over Sheet: Model Launch Configurator
    if let Some(path) = state.launch_config_path.clone() {
        let mut close_sheet = false;
        let mut save_profile = false;
        let out =
            Sheet::new("newt-launch-config", "Launch Configuration").show(ctx, t, |ui, _ring| {
                let leaf = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&path);
                ui.label(egui::RichText::new(leaf).strong().color(rgb(t.text)));
                ui.add_space(8.0_f32);

                ui.horizontal(|ui| {
                    ui.label("Context size (0 = auto):");
                    ui.add(
                        egui::DragValue::new(&mut state.launch_draft.ctx_size).range(0..=262144),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("GPU layers (-1 = auto, 0 = CPU, 999 = all):");
                    ui.add(
                        egui::DragValue::new(&mut state.launch_draft.n_gpu_layers).range(-1..=999),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Flash Attention (-1 auto, 0 off, 1 on):");
                    ui.add(egui::DragValue::new(&mut state.launch_draft.flash_attn).range(-1..=1));
                });
                ui.horizontal(|ui| {
                    ui.label("Temperature:");
                    ui.add(
                        egui::Slider::new(&mut state.launch_draft.temperature, 0.0..=2.0)
                            .step_by(0.05),
                    );
                });
                ui.add_space(10.0_f32);
                ui.horizontal(|ui| {
                    if Button::new(Kind::Primary, "Save Profile")
                        .show(ui, t, m)
                        .clicked()
                    {
                        save_profile = true;
                        close_sheet = true;
                    }
                    if Button::new(Kind::Ghost, "Cancel").show(ui, t, m).clicked() {
                        close_sheet = true;
                    }
                });
            });
        if save_profile {
            let draft = state.launch_draft.clone();
            state.config.model_profiles.insert(path, draft);
            let _ = state.engine.save_config(&state.config, None);
            state.push_toast("Saved model launch profile", now);
        }
        if close_sheet || out == SheetOutcome::Closed {
            state.launch_config_path = None;
        }
    }

    // Slide-over Sheet: Hugging Face Quant Picker
    if let Some(repo_id) = state.hf_repo_sheet.clone() {
        let mut pull_choice: Option<(String, String)> = None;
        let out =
            Sheet::new("newt-hf-quants", format!("Quants: {repo_id}")).show(ctx, t, |ui, _ring| {
                if state.hf_repo_loading {
                    ui.label("Fetching GGUF files from Hugging Face...");
                } else if state.hf_repo_files.is_empty() {
                    ui.label("No .gguf files found in this repository.");
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("hf-quants-scroll")
                        .show(ui, |ui| {
                            for f in &state.hf_repo_files {
                                ui.horizontal_wrapped(|ui| {
                                    fit_chip(ui, t, f.fit.verdict);
                                    chip(ui, t, ChipKind::Neutral, &f.quant_label);
                                    ui.label(
                                        egui::RichText::new(format_bytes(f.size_bytes))
                                            .color(rgb(t.text_dim)),
                                    );
                                    if Button::new(Kind::Primary, "Pull").show(ui, t, m).clicked() {
                                        pull_choice = Some((f.repo_id.clone(), f.filename.clone()));
                                    }
                                });
                                ui.label(
                                    egui::RichText::new(&f.filename)
                                        .monospace()
                                        .color(rgb(t.text_dim)),
                                );
                                ui.add_space(6.0_f32);
                            }
                        });
                }
            });
        if let Some((repo, file)) = pull_choice {
            state.start_pull(repo, file);
            state.hf_repo_sheet = None;
        } else if out == SheetOutcome::Closed {
            state.hf_repo_sheet = None;
        }
    }

    // Modal Dialog: Confirm Delete Model
    if let Some(path) = state.confirm_delete_path.clone() {
        let leaf = std::path::Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path);
        let outcome = Dialog::new("confirm-delete-model", "Delete local model?")
            .body(format!(
                "This removes {leaf} (and any sibling GGUF shards) from disk. This action cannot be undone."
            ))
            .tone(Tone::Destructive)
            .action(DialogAction::new("Cancel"))
            .action(DialogAction::new("Delete").primary())
            .default_action(0)
            .show(ctx, t);
        match outcome {
            DialogOutcome::Open => {}
            DialogOutcome::Action(1) => {
                state.confirm_delete_path = None;
                state.worker.spawn_remove_model(path);
            }
            DialogOutcome::Action(_) | DialogOutcome::Dismissed => {
                state.confirm_delete_path = None;
            }
        }
    }

    // Modal Dialog: Shortcuts Reference
    if state.shortcuts_open {
        let outcome = Dialog::new("newt-shortcuts", "Keyboard Shortcuts")
            .body(
                "Cmd/Ctrl+K  Command Palette\n\
                 Cmd/Ctrl+1..5  Switch Views (Models, Chat, Discover, Doctor, Ops)\n\
                 Cmd/Ctrl+B  Toggle Sidebar\n\
                 Cmd/Ctrl+,  Appearance & Themes\n\
                 Cmd/Ctrl+T  New Chat Tab\n\
                 Cmd/Ctrl+Enter  Send Chat Message\n\
                 Cmd/Ctrl+R  Refresh Local Models",
            )
            .action(DialogAction::new("Close").primary())
            .show(ctx, t);
        if outcome != DialogOutcome::Open {
            state.shortcuts_open = false;
        }
    }

    // Command Palette
    if state.palette_open {
        let (entries, actions) = build_palette(&state);
        let outcome = {
            let AppState {
                palette_query,
                palette_highlight,
                ..
            } = &mut *state;
            Palette::new("newt-palette", &entries).show(ctx, t, palette_query, palette_highlight)
        };
        match outcome {
            PaletteOutcome::Open => {}
            PaletteOutcome::Closed => state.palette_open = false,
            PaletteOutcome::Chosen(idx) => {
                state.palette_open = false;
                if let Some(act) = actions.get(idx).cloned() {
                    dispatch_palette_action(act, &mut state, &mut layout, now);
                }
            }
        }
    }

    // Toast notifications overlay
    let _ = state.toasts.show(ctx, t, now);
}

fn build_toolbar_status(state: &AppState) -> String {
    let backend = state
        .hardware
        .as_ref()
        .map(|h| h.backend_summary.as_str())
        .unwrap_or("Detecting hardware...");
    if let Some(srv) = &state.embedded_server {
        format!("{backend} · Serving :{}", srv.port)
    } else {
        format!("{backend} · Cmd+K Palette")
    }
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut AppState, layout: &mut UiLayout) {
    let cmd = egui::Modifiers::COMMAND;
    if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, egui::Key::K))) {
        state.palette_open = !state.palette_open;
        state.palette_query.clear();
        state.palette_highlight = 0;
    }
    if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, egui::Key::B))) {
        layout.sidebar("main", 252.0_f32).toggle();
    }
    if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, egui::Key::Comma))) {
        state.appearance_open = !state.appearance_open;
    }
    if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, egui::Key::T))) {
        state.new_chat_tab();
        state.active_view = View::Chat;
    }
    if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, egui::Key::R))) {
        state.scanning_models = true;
        state
            .worker
            .spawn_refresh_models(state.config.extra_dirs.clone());
    }
    for (key, view) in [
        (egui::Key::Num1, View::Models),
        (egui::Key::Num2, View::Chat),
        (egui::Key::Num3, View::Discover),
        (egui::Key::Num4, View::Doctor),
        (egui::Key::Num5, View::Ops),
    ] {
        if ctx.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(cmd, key))) {
            state.active_view = view;
        }
    }
}

fn dispatch_palette_action(
    act: PaletteAction,
    state: &mut AppState,
    layout: &mut UiLayout,
    now: f64,
) {
    match act {
        PaletteAction::SwitchView(v) => state.active_view = v,
        PaletteAction::ToggleSidebar => {
            layout.sidebar("main", 252.0_f32).toggle();
        }
        PaletteAction::OpenAppearance => state.appearance_open = true,
        PaletteAction::OpenShortcuts => state.shortcuts_open = true,
        PaletteAction::RefreshModels => {
            state.scanning_models = true;
            state
                .worker
                .spawn_refresh_models(state.config.extra_dirs.clone());
        }
        PaletteAction::NewChat => {
            state.new_chat_tab();
            state.active_view = View::Chat;
        }
        PaletteAction::ChatWithModel(path) => {
            if state.loaded_model_path.as_deref() != Some(path.as_str()) {
                state.start_loading_model(path);
            }
            state.active_view = View::Chat;
        }
        PaletteAction::InspectModel(path) => {
            state.doctor_path = path.clone();
            state.doctor_busy = true;
            state
                .worker
                .spawn_inspect_gguf(path, state.doctor_scan_weights);
            state.active_view = View::Doctor;
        }
        PaletteAction::StopServer => {
            if let Some(mut srv) = state.embedded_server.take() {
                srv.stop();
                state.push_toast("Embedded HTTP server stopped", now);
            }
        }
    }
}

fn poll_file_picker(state: &mut AppState, now: f64) {
    let result = state
        .pending_pick
        .as_ref()
        .and_then(|(pending, _)| pending.poll());
    let Some(outcome) = result else { return };
    let purpose = state.pending_pick.take().map(|(_, p)| p);
    match outcome {
        FilePickOutcome::Picked(path) => {
            let p = path.to_string_lossy().into_owned();
            match purpose {
                Some(FilePickPurpose::OpenModelForDoctor) => {
                    state.doctor_path = p.clone();
                    state.doctor_busy = true;
                    state
                        .worker
                        .spawn_inspect_gguf(p, state.doctor_scan_weights);
                    state.active_view = View::Doctor;
                }
                Some(FilePickPurpose::AddModelFolder) => {
                    if !state.config.extra_dirs.contains(&p) {
                        state.config.extra_dirs.push(p.clone());
                        let _ = state.engine.save_config(&state.config, None);
                    }
                    state.scanning_models = true;
                    state
                        .worker
                        .spawn_refresh_models(state.config.extra_dirs.clone());
                    state.push_toast(format!("Added folder {p}"), now);
                }
                Some(FilePickPurpose::OpenModelForChat) => {
                    state.start_loading_model(p);
                    state.active_view = View::Chat;
                }
                None => {}
            }
        }
        FilePickOutcome::PickedMany(_) | FilePickOutcome::Cancelled => {}
        FilePickOutcome::Failed(reason) => {
            state.push_toast(format!("File dialog unavailable: {reason}"), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use newt_engine::MockEngine;

    #[test]
    fn initial_state_loads_mock_hardware_models_and_catalog() {
        let state = AppState::new_sync(Arc::new(MockEngine::default()));
        assert_eq!(state.active_view, View::Models);
        assert!(state.hardware.is_some());
        assert_eq!(state.models.len(), 2);
        assert!(!state.catalog.is_empty());
    }

    #[test]
    fn palette_includes_views_and_discovered_models() {
        let state = AppState::new_sync(Arc::new(MockEngine::default()));
        let (entries, actions) = build_palette(&state);
        assert_eq!(entries.len(), actions.len());
        assert!(entries.iter().any(|e| e.title.contains("View: Chat")));
        assert!(entries.iter().any(|e| e.title.contains("qwen3-8b")));
    }
}
