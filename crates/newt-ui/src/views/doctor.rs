//! View 4: Doctor — non-destructive GGUF v2/v3 inspector, repairer, chat template injector, NaN/Inf scan, env diagnostics.

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::dialogs::Dialog as FileDialog;
use bevy_ui_app::egui::{self, RichText, Ui};
use bevy_ui_app::kit::button::{Button, Kind, Motion, State as BtnState};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::field::TextField;
use bevy_ui_app::kit::pane::rgb;
use newt_engine::{GgufIssueSeverity, format_bytes, format_params};

use crate::state::{AppState, FilePickPurpose};
use crate::views::section_card;

pub fn draw(ui: &mut Ui, t: &Tokens, m: Motion, state: &mut AppState) {
    // Target file picker & inspect controls
    section_card(ui, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.allocate_ui(egui::vec2(380.0_f32, 32.0_f32), |ui| {
                TextField::new(&mut state.doctor_path, "GGUF path")
                    .hint("/path/to/model.gguf")
                    .show(ui, t);
            });
            if Button::new(Kind::Secondary, "Browse...")
                .show(ui, t, m)
                .clicked()
            {
                let pending = FileDialog::open_file("Select GGUF file to inspect")
                    .filter("GGUF models", &["gguf"])
                    .spawn();
                state.pending_pick = Some((pending, FilePickPurpose::OpenModelForDoctor));
            }
            ui.checkbox(&mut state.doctor_scan_weights, "Scan NaN/Inf weights");
            let inspect_btn = Button::new(
                Kind::Primary,
                if state.doctor_busy {
                    "Inspecting..."
                } else {
                    "Inspect GGUF"
                },
            );
            let inspect_btn = if state.doctor_busy || state.doctor_path.trim().is_empty() {
                inspect_btn.state(BtnState::Disabled)
            } else {
                inspect_btn
            };
            if inspect_btn.show(ui, t, m).clicked() {
                state.doctor_busy = true;
                state.doctor_repair_result = None;
                state.worker.spawn_inspect_gguf(
                    state.doctor_path.trim().to_string(),
                    state.doctor_scan_weights,
                );
            }
        });
    });

    ui.add_space(10.0_f32);

    egui::ScrollArea::vertical()
        .id_salt("doctor-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(insp) = state.doctor_inspection.clone() {
                // Header & model summary
                section_card(ui, t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        chip(
                            ui,
                            t,
                            if insp.valid {
                                ChipKind::Done
                            } else {
                                ChipKind::Blocked
                            },
                            if insp.valid { "Valid GGUF" } else { "Damaged GGUF" },
                        );
                        ui.label(
                            RichText::new(if insp.model_name.is_empty() {
                                &insp.path
                            } else {
                                &insp.model_name
                            })
                            .strong()
                            .color(rgb(t.text)),
                        );
                        chip(ui, t, ChipKind::Neutral, &format!("v{}", insp.version));
                        if insp.big_endian {
                            chip(ui, t, ChipKind::Working, "Big Endian");
                        }
                        if insp.split_count > 1 {
                            chip(
                                ui,
                                t,
                                ChipKind::Neutral,
                                &format!("Shard {}/{}", insp.split_no, insp.split_count),
                            );
                        }
                    });
                    ui.add_space(6.0_f32);
                    ui.label(
                        RichText::new(format!(
                            "Arch: {} · Quant: {} · Params: {} · Layers: {} · Ctx: {} · Tensors: {} · KV: {} · Alignment: {} · Size: {} · Chat template: {}",
                            if insp.architecture.is_empty() {
                                "missing"
                            } else {
                                &insp.architecture
                            },
                            insp.quant_label,
                            format_params(insp.param_count),
                            insp.n_layers,
                            insp.context_length,
                            insp.n_tensors,
                            insp.n_kv,
                            insp.alignment,
                            format_bytes(insp.file_size),
                            if insp.has_chat_template { "yes" } else { "missing" }
                        ))
                        .color(rgb(t.text_dim)),
                    );
                });

                ui.add_space(8.0_f32);

                // Issues list
                section_card(ui, t, |ui| {
                    ui.label(
                        RichText::new(format!("Diagnostics ({} finding(s))", insp.issues.len()))
                            .strong()
                            .color(rgb(t.text)),
                    );
                    ui.add_space(6.0_f32);
                    if insp.issues.is_empty() {
                        ui.label(
                            RichText::new("No structural issues detected.").color(rgb(t.text_dim)),
                        );
                    } else {
                        for iss in &insp.issues {
                            ui.horizontal_wrapped(|ui| {
                                let kind = match iss.severity {
                                    GgufIssueSeverity::Error => ChipKind::Blocked,
                                    GgufIssueSeverity::Warning => ChipKind::Working,
                                    GgufIssueSeverity::Info => ChipKind::Neutral,
                                };
                                chip(ui, t, kind, &iss.code);
                                ui.label(RichText::new(&iss.message).color(rgb(t.text)));
                                if iss.auto_repairable {
                                    chip(ui, t, ChipKind::Done, "Auto-repairable");
                                }
                            });
                            if !iss.suggestion.is_empty() {
                                ui.label(
                                    RichText::new(format!("  Fix: {}", iss.suggestion))
                                        .color(rgb(t.text_dim)),
                                );
                            }
                            ui.add_space(4.0_f32);
                        }
                    }
                });

                ui.add_space(8.0_f32);

                // Non-destructive Repair controls
                section_card(ui, t, |ui| {
                    ui.label(
                        RichText::new("Non-Destructive Repair (4 MiB streaming + .bak backup)")
                            .strong()
                            .color(rgb(t.text)),
                    );
                    ui.add_space(6.0_f32);
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut state.doctor_repair_opts.dry_run, "Dry run");
                        ui.checkbox(&mut state.doctor_repair_opts.create_backup, "Keep .bak backup");
                        ui.checkbox(&mut state.doctor_repair_opts.fix_alignment, "Fix alignment");
                        ui.checkbox(&mut state.doctor_repair_opts.strip_trailing, "Strip trailing bytes");
                        ui.checkbox(&mut state.doctor_repair_opts.fix_duplicates, "Fix duplicate keys");
                        ui.checkbox(&mut state.doctor_repair_opts.fix_architecture, "Infer architecture");
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            &mut state.doctor_repair_opts.inject_chat_template,
                            "Inject chat template:",
                        );
                        for preset in ["auto", "chatml", "llama3", "gemma", "mistral", "deepseek"] {
                            let kind = if state.doctor_repair_opts.chat_template_spec == preset {
                                Kind::Primary
                            } else {
                                Kind::Ghost
                            };
                            if Button::new(kind, preset).show(ui, t, m).clicked() {
                                state.doctor_repair_opts.chat_template_spec = preset.into();
                                state.doctor_repair_opts.inject_chat_template = true;
                            }
                        }
                    });
                    ui.add_space(6.0_f32);
                    let run_repair = Button::new(
                        Kind::Primary,
                        if state.doctor_repair_opts.dry_run {
                            "Preview Repair (Dry Run)"
                        } else {
                            "Run Repair"
                        },
                    );
                    let run_repair = if state.doctor_busy {
                        run_repair.state(BtnState::Disabled)
                    } else {
                        run_repair
                    };
                    if run_repair.show(ui, t, m).clicked() {
                        state.doctor_busy = true;
                        state
                            .worker
                            .spawn_repair_gguf(insp.path.clone(), state.doctor_repair_opts.clone());
                    }

                    if let Some(res) = &state.doctor_repair_result {
                        ui.add_space(6.0_f32);
                        chip(
                            ui,
                            t,
                            if res.ok { ChipKind::Done } else { ChipKind::Blocked },
                            if res.ok { "Repair OK" } else { "Repair Failed" },
                        );
                        for act in &res.actions {
                            ui.label(RichText::new(format!("• {act}")).color(rgb(t.text_dim)));
                        }
                        if !res.backup_path.is_empty() {
                            ui.label(
                                RichText::new(format!("Backup saved: {}", res.backup_path))
                                    .color(rgb(t.text_dim)),
                            );
                        }
                        if !res.error.is_empty() {
                            ui.label(RichText::new(&res.error).color(rgb(t.blocked)));
                        }
                    }
                });

                ui.add_space(8.0_f32);

                // Collapsible KV & Tensor tables
                section_card(ui, t, |ui| {
                    ui.horizontal(|ui| {
                        if Button::new(Kind::Ghost, if state.doctor_show_kv { "Hide KV Metadata" } else { "Show KV Metadata" })
                            .show(ui, t, m)
                            .clicked()
                        {
                            state.doctor_show_kv = !state.doctor_show_kv;
                        }
                        if Button::new(
                            Kind::Ghost,
                            if state.doctor_show_tensors {
                                "Hide Tensors"
                            } else {
                                "Show Tensors"
                            },
                        )
                        .show(ui, t, m)
                        .clicked()
                        {
                            state.doctor_show_tensors = !state.doctor_show_tensors;
                        }
                    });
                    if state.doctor_show_kv {
                        ui.add_space(6.0_f32);
                        for (k, v) in insp.kv_preview.iter().take(64) {
                            ui.label(
                                RichText::new(format!("{k} = {v}"))
                                    .monospace()
                                    .color(rgb(t.text_dim)),
                            );
                        }
                    }
                    if state.doctor_show_tensors {
                        ui.add_space(6.0_f32);
                        for tensor in insp.tensors.iter().take(64) {
                            ui.label(
                                RichText::new(format!(
                                    "{:<42} {:<8} {:?} ({})",
                                    tensor.name,
                                    tensor.type_name,
                                    tensor.dims,
                                    format_bytes(tensor.byte_size)
                                ))
                                .monospace()
                                .color(rgb(t.text_dim)),
                            );
                        }
                    }
                });

                ui.add_space(8.0_f32);
            }

            // Environment & backend diagnostics
            section_card(ui, t, |ui| {
                ui.label(
                    RichText::new("Environment & Backend Diagnostics")
                        .strong()
                        .color(rgb(t.text)),
                );
                ui.add_space(4.0_f32);
                ui.label(
                    RichText::new(format!(
                        "Engine: {} · Models dir: {} · Config: {}",
                        state.engine.backend_label(),
                        state.dirs.models,
                        state.dirs.config
                    ))
                    .color(rgb(t.text_dim)),
                );
            });
        });
}
