//! View 1: Local Models — auto-discovery, hardware fit badges, VRAM/RAM gauges, Launch Configurator, Exact Fit, Bench, Delete.

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::dialogs::Dialog as FileDialog;
use bevy_ui_app::egui::{self, RichText, Ui};
use bevy_ui_app::kit::button::{Button, Kind, Motion, State as BtnState};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::field::TextField;
use bevy_ui_app::kit::pane::rgb;
use newt_engine::{format_bytes, format_params};

use crate::state::{AppState, FilePickPurpose, ModelSort, View};
use crate::views::{fit_chip, meter_bar, section_card};

pub fn draw(ui: &mut Ui, t: &Tokens, m: Motion, state: &mut AppState, now: f64) {
    // Hardware summary bar
    section_card(ui, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(hw) = &state.hardware {
                ui.label(
                    RichText::new(&hw.backend_summary)
                        .strong()
                        .color(rgb(t.text)),
                );
                if hw.unified_memory {
                    chip(ui, t, ChipKind::Done, "Unified Memory");
                }
                if hw.total_vram > 0 {
                    let used = hw.total_vram.saturating_sub(hw.free_vram);
                    let pct = used as f32 / hw.total_vram as f32;
                    ui.label(
                        RichText::new(format!(
                            "VRAM free {} / {}",
                            format_bytes(hw.free_vram),
                            format_bytes(hw.total_vram)
                        ))
                        .color(rgb(t.text_dim)),
                    );
                    meter_bar(ui, t, pct, t.accent, 96.0_f32);
                }
                ui.label(
                    RichText::new(format!(
                        "RAM free {} / {} · {} threads",
                        format_bytes(hw.host_ram_available),
                        format_bytes(hw.host_ram_total),
                        hw.cpu_threads
                    ))
                    .color(rgb(t.text_dim)),
                );
            } else {
                ui.label(RichText::new("Detecting local hardware...").color(rgb(t.text_dim)));
            }
        });
    });

    ui.add_space(10.0_f32);

    // Filter, sort & action bar
    ui.horizontal_wrapped(|ui| {
        ui.allocate_ui(egui::vec2(240.0_f32, 32.0_f32), |ui| {
            TextField::search(&mut state.model_filter, "Filter local models")
                .hint("Filter models, arch, quant...")
                .show(ui, t);
        });
        for sort in ModelSort::ALL {
            let kind = if state.model_sort == sort {
                Kind::Primary
            } else {
                Kind::Ghost
            };
            if Button::new(kind, sort.label()).show(ui, t, m).clicked() {
                state.model_sort = sort;
            }
        }
        if Button::new(Kind::Secondary, "Open GGUF")
            .show(ui, t, m)
            .clicked()
        {
            let pending = FileDialog::open_file("Open GGUF model")
                .filter("GGUF models", &["gguf"])
                .spawn();
            state.pending_pick = Some((pending, FilePickPurpose::OpenModelForChat));
        }
        if Button::new(Kind::Secondary, "Add Folder")
            .show(ui, t, m)
            .clicked()
        {
            let pending = FileDialog::folder("Add GGUF model directory").spawn();
            state.pending_pick = Some((pending, FilePickPurpose::AddModelFolder));
        }
        let refresh = Button::new(
            Kind::Secondary,
            if state.scanning_models {
                "Scanning..."
            } else {
                "Refresh"
            },
        );
        let refresh = if state.scanning_models {
            refresh.state(BtnState::Disabled)
        } else {
            refresh
        };
        if refresh.show(ui, t, m).clicked() {
            state.scanning_models = true;
            state
                .worker
                .spawn_refresh_models(state.config.extra_dirs.clone());
        }
    });

    ui.add_space(10.0_f32);

    // Filter and sort model indices
    let needle = state.model_filter.trim().to_ascii_lowercase();
    let mut indices: Vec<usize> = state
        .models
        .iter()
        .enumerate()
        .filter(|(_, model)| {
            if needle.is_empty() {
                return true;
            }
            model.name.to_ascii_lowercase().contains(&needle)
                || model
                    .info
                    .architecture
                    .to_ascii_lowercase()
                    .contains(&needle)
                || model
                    .info
                    .quant_label
                    .to_ascii_lowercase()
                    .contains(&needle)
                || model.source.to_ascii_lowercase().contains(&needle)
        })
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let ma = &state.models[a];
        let mb = &state.models[b];
        match state.model_sort {
            ModelSort::Fit => ma
                .fit
                .verdict
                .sort_rank()
                .cmp(&mb.fit.verdict.sort_rank())
                .then_with(|| ma.name.cmp(&mb.name)),
            ModelSort::Name => ma.name.cmp(&mb.name),
            ModelSort::Size => mb.info.total_shards_size.cmp(&ma.info.total_shards_size),
            ModelSort::Quant => ma.info.quant_label.cmp(&mb.info.quant_label),
        }
    });

    if indices.is_empty() {
        section_card(ui, t, |ui| {
            ui.label(
                RichText::new("No local GGUF models found.")
                    .strong()
                    .color(rgb(t.text)),
            );
            ui.add_space(4.0_f32);
            ui.label(
                RichText::new(format!(
                    "Drop .gguf files into {}, add an existing folder, or pull a model from Discover.",
                    state.dirs.models
                ))
                .color(rgb(t.text_dim)),
            );
            ui.add_space(8.0_f32);
            if Button::new(Kind::Primary, "Browse Discover")
                .show(ui, t, m)
                .clicked()
            {
                state.active_view = View::Discover;
            }
        });
        return;
    }

    let mut action_chat: Option<String> = None;
    let mut action_serve: Option<String> = None;
    let mut action_config: Option<String> = None;
    let mut action_fit: Option<(String, u32)> = None;
    let mut action_inspect: Option<String> = None;
    let mut action_bench: Option<String> = None;
    let mut action_delete: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("models-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for idx in indices {
                let model = &state.models[idx];
                let is_loaded = state.loaded_model_path.as_deref() == Some(model.path.as_str());
                let is_loading = state.loading_model_path.as_deref() == Some(model.path.as_str());
                let is_benching = state.bench_in_progress.as_deref() == Some(model.path.as_str());
                let bench_entry = state.config.bench_cache.get(&model.path).cloned();

                section_card(ui, t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        fit_chip(ui, t, model.fit.verdict);
                        ui.label(RichText::new(&model.name).strong().color(rgb(t.text)));
                        chip(ui, t, ChipKind::Neutral, &model.source);
                        if !model.info.quant_label.is_empty() {
                            chip(ui, t, ChipKind::Neutral, &model.info.quant_label);
                        }
                        if is_loaded {
                            chip(ui, t, ChipKind::Done, "Loaded");
                        }
                        if !model.mmproj_path.is_empty() {
                            chip(ui, t, ChipKind::Neutral, "+Vision");
                        }
                        if !model.mtp_draft_path.is_empty() {
                            chip(ui, t, ChipKind::Neutral, "+MTP");
                        }
                    });

                    ui.add_space(4.0_f32);
                    ui.horizontal_wrapped(|ui| {
                        let size_bytes = if model.info.total_shards_size > 0 {
                            model.info.total_shards_size
                        } else {
                            model.info.file_size
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} · {} params · {} layers · {} · ctx {} · est {:.0} tok/s",
                                if model.info.architecture.is_empty() {
                                    "unknown arch"
                                } else {
                                    &model.info.architecture
                                },
                                format_params(model.info.param_count),
                                model.info.n_layers,
                                format_bytes(size_bytes),
                                model.fit.context_length,
                                model.fit.est_tok_per_sec,
                            ))
                            .color(rgb(t.text_dim)),
                        );
                        if let Some(b) = &bench_entry {
                            chip(
                                ui,
                                t,
                                ChipKind::Done,
                                &format!("Bench {:.0}/{:.0} tok/s", b.pp_tps, b.tg_tps),
                            );
                        }
                    });

                    if model.fit.vram_usage_pct > 0.0 {
                        ui.add_space(4.0_f32);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("VRAM {:.0}%", model.fit.vram_usage_pct))
                                    .color(rgb(t.text_dim)),
                            );
                            meter_bar(
                                ui,
                                t,
                                (model.fit.vram_usage_pct / 100.0) as f32,
                                t.accent,
                                120.0_f32,
                            );
                            if !model.fit.headline.is_empty() {
                                ui.label(RichText::new(&model.fit.headline).color(rgb(t.text_dim)));
                            }
                        });
                    }

                    ui.add_space(6.0_f32);
                    ui.horizontal_wrapped(|ui| {
                        let chat_btn = Button::new(
                            Kind::Primary,
                            if is_loading { "Loading..." } else { "Chat" },
                        );
                        let chat_btn = if is_loading {
                            chat_btn.state(BtnState::Disabled)
                        } else {
                            chat_btn
                        };
                        if chat_btn.show(ui, t, m).clicked() {
                            action_chat = Some(model.path.clone());
                        }
                        if Button::new(Kind::Secondary, "Serve")
                            .show(ui, t, m)
                            .clicked()
                        {
                            action_serve = Some(model.path.clone());
                        }
                        if Button::new(Kind::Secondary, "Configure")
                            .show(ui, t, m)
                            .clicked()
                        {
                            action_config = Some(model.path.clone());
                        }
                        if Button::new(Kind::Ghost, "Exact Fit")
                            .show(ui, t, m)
                            .clicked()
                        {
                            action_fit =
                                Some((model.path.clone(), model.fit.context_length.max(4096)));
                        }
                        if Button::new(Kind::Ghost, "Inspect").show(ui, t, m).clicked() {
                            action_inspect = Some(model.path.clone());
                        }
                        let bench_btn = Button::new(
                            Kind::Ghost,
                            if is_benching { "Benching..." } else { "Bench" },
                        );
                        let bench_btn = if is_benching {
                            bench_btn.state(BtnState::Disabled)
                        } else {
                            bench_btn
                        };
                        if bench_btn.show(ui, t, m).clicked() {
                            action_bench = Some(model.path.clone());
                        }
                        if Button::new(Kind::Danger, "Delete").show(ui, t, m).clicked() {
                            action_delete = Some(model.path.clone());
                        }
                    });
                });
                ui.add_space(8.0_f32);
            }
        });

    if let Some(path) = action_chat {
        if state.loaded_model_path.as_deref() != Some(path.as_str()) {
            state.start_loading_model(path);
        }
        state.active_view = View::Chat;
    }
    if let Some(path) = action_serve {
        state.ops_model_path = Some(path.clone());
        if state.loaded_model_path.as_deref() != Some(path.as_str()) {
            state.start_loading_model(path);
        }
        state.active_view = View::Ops;
    }
    if let Some(path) = action_config {
        state.launch_draft = state
            .config
            .model_profiles
            .get(&path)
            .cloned()
            .unwrap_or_default();
        state.launch_config_path = Some(path);
    }
    if let Some((path, ctx_len)) = action_fit {
        state.push_toast("Running exact llama_params_fit()...", now);
        state.worker.spawn_exact_fit(path, ctx_len);
    }
    if let Some(path) = action_inspect {
        state.doctor_path = path.clone();
        state.doctor_busy = true;
        state
            .worker
            .spawn_inspect_gguf(path, state.doctor_scan_weights);
        state.active_view = View::Doctor;
    }
    if let Some(path) = action_bench {
        let params = state.session_params_for(&path);
        state.bench_in_progress = Some(path.clone());
        state.worker.spawn_bench(path, params);
    }
    if let Some(path) = action_delete {
        state.confirm_delete_path = Some(path);
    }
}
