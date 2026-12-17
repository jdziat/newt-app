//! View 3: Discover & Pull — starter catalog pre-scored against local hardware + live Hugging Face GGUF search & pull queue.

use std::sync::atomic::Ordering;

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::egui::{self, RichText, Ui};
use bevy_ui_app::kit::button::{Button, Kind, Motion, State as BtnState};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::field::TextField;
use bevy_ui_app::kit::pane::rgb;
use newt_engine::format_bytes;

use crate::state::AppState;
use crate::views::{fit_chip, meter_bar, section_card};

pub fn draw(ui: &mut Ui, t: &Tokens, m: Motion, state: &mut AppState) {
    // Active pull queue bar
    if !state.pulls.is_empty() {
        section_card(ui, t, |ui| {
            ui.label(
                RichText::new(format!("Active Downloads ({})", state.pulls.len()))
                    .strong()
                    .color(rgb(t.text)),
            );
            ui.add_space(6.0_f32);
            for pull in &state.pulls {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&pull.filename).strong().color(rgb(t.text)));
                    let frac = if pull.total_bytes > 0 {
                        pull.bytes_downloaded as f32 / pull.total_bytes as f32
                    } else {
                        0.0_f32
                    };
                    meter_bar(ui, t, frac, t.accent, 140.0_f32);
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            format_bytes(pull.bytes_downloaded),
                            if pull.total_bytes > 0 {
                                format_bytes(pull.total_bytes)
                            } else {
                                "?".into()
                            }
                        ))
                        .color(rgb(t.text_dim)),
                    );
                    if Button::new(Kind::Danger, "Cancel").show(ui, t, m).clicked() {
                        pull.cancel.store(true, Ordering::Relaxed);
                    }
                });
            }
        });
        ui.add_space(10.0_f32);
    }

    // Live Hugging Face search bar
    let mut trigger_search = false;
    ui.horizontal(|ui| {
        ui.allocate_ui(egui::vec2(320.0_f32, 32.0_f32), |ui| {
            let resp = TextField::search(&mut state.hf_query, "Search Hugging Face GGUFs")
                .hint("Search Hugging Face (e.g. qwen3, llama, gemma)...")
                .show(ui, t);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_search = true;
            }
        });
        let btn = Button::new(
            Kind::Primary,
            if state.hf_searching {
                "Searching..."
            } else {
                "Search HF"
            },
        );
        let btn = if state.hf_searching || state.hf_query.trim().is_empty() {
            btn.state(BtnState::Disabled)
        } else {
            btn
        };
        if btn.show(ui, t, m).clicked() {
            trigger_search = true;
        }
    });

    if trigger_search && !state.hf_query.trim().is_empty() {
        state.hf_searching = true;
        state
            .worker
            .spawn_hf_search(state.hf_query.trim().to_string());
    }

    ui.add_space(12.0_f32);

    let mut open_repo: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("discover-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !state.hf_results.is_empty() {
                ui.label(
                    RichText::new(format!("Hugging Face Results ({})", state.hf_results.len()))
                        .strong()
                        .color(rgb(t.text)),
                );
                ui.add_space(6.0_f32);
                for row in &state.hf_results {
                    section_card(ui, t, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&row.repo_id).strong().color(rgb(t.text)));
                            chip(ui, t, ChipKind::Neutral, &format!("{} dl", row.downloads));
                            chip(ui, t, ChipKind::Neutral, &format!("{} likes", row.likes));
                            if Button::new(Kind::Secondary, "Inspect Quants")
                                .show(ui, t, m)
                                .clicked()
                            {
                                open_repo = Some(row.repo_id.clone());
                            }
                        });
                    });
                    ui.add_space(6.0_f32);
                }
                ui.add_space(10.0_f32);
            }

            ui.label(
                RichText::new("Starter Catalog (Pre-scored for Your Hardware)")
                    .strong()
                    .color(rgb(t.text)),
            );
            ui.add_space(6.0_f32);

            for entry in &state.catalog {
                let fit = state
                    .engine
                    .estimate_fit_from_size(entry.approx_bytes, 4096)
                    .unwrap_or_default();
                section_card(ui, t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        fit_chip(ui, t, fit.verdict);
                        ui.label(RichText::new(&entry.alias).strong().color(rgb(t.text)));
                        chip(ui, t, ChipKind::Neutral, &entry.default_quant);
                        chip(ui, t, ChipKind::Neutral, &entry.size_hint);
                        ui.label(RichText::new(&entry.hf_repo).color(rgb(t.text_dim)));
                    });
                    if !entry.description.is_empty() {
                        ui.add_space(4.0_f32);
                        ui.label(RichText::new(&entry.description).color(rgb(t.text_dim)));
                    }
                    ui.add_space(6.0_f32);
                    if Button::new(Kind::Primary, "Browse Quants & Pull")
                        .show(ui, t, m)
                        .clicked()
                    {
                        open_repo = Some(entry.hf_repo.clone());
                    }
                });
                ui.add_space(8.0_f32);
            }
        });

    if let Some(repo) = open_repo {
        state.hf_repo_sheet = Some(repo.clone());
        state.hf_repo_loading = true;
        state.hf_repo_files.clear();
        state.worker.spawn_hf_repo_files(repo);
    }
}
