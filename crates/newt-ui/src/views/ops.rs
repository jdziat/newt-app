//! View 5: Ops — GPU/RAM telemetry, embedded OpenAI-compatible HTTP server, external `llama-server` probes, live logs.

use std::sync::Arc;

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::egui::{self, RichText, Ui};
use bevy_ui_app::kit::button::{Button, Kind, Motion};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::field::TextField;
use bevy_ui_app::kit::pane::rgb;
use newt_engine::{EmbeddedServer, format_bytes};

use crate::state::AppState;
use crate::views::{meter_bar, section_card};

pub fn draw(ui: &mut Ui, t: &Tokens, m: Motion, state: &mut AppState, now: f64) {
    egui::ScrollArea::vertical()
        .id_salt("ops-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Hardware telemetry
            section_card(ui, t, |ui| {
                ui.label(
                    RichText::new("Hardware & Accelerator Telemetry")
                        .strong()
                        .color(rgb(t.text)),
                );
                ui.add_space(6.0_f32);
                if let Some(hw) = &state.hardware {
                    for dev in &hw.devices {
                        ui.horizontal_wrapped(|ui| {
                            chip(
                                ui,
                                t,
                                if dev.is_gpu {
                                    ChipKind::Done
                                } else {
                                    ChipKind::Neutral
                                },
                                &dev.device_type,
                            );
                            ui.label(RichText::new(&dev.name).strong().color(rgb(t.text)));
                            ui.label(RichText::new(&dev.description).color(rgb(t.text_dim)));
                            if dev.memory_total > 0 {
                                let used = dev.memory_total.saturating_sub(dev.memory_free);
                                meter_bar(
                                    ui,
                                    t,
                                    used as f32 / dev.memory_total as f32,
                                    t.accent,
                                    110.0_f32,
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} free / {}",
                                        format_bytes(dev.memory_free),
                                        format_bytes(dev.memory_total)
                                    ))
                                    .color(rgb(t.text_dim)),
                                );
                            }
                        });
                        ui.add_space(4.0_f32);
                    }
                    ui.label(
                        RichText::new(format!(
                            "Host RAM: {} free / {} · Physical cores: {} · Threads: {} · Unified memory: {}",
                            format_bytes(hw.host_ram_available),
                            format_bytes(hw.host_ram_total),
                            hw.cpu_physical_cores,
                            hw.cpu_threads,
                            if hw.unified_memory { "yes" } else { "no" }
                        ))
                        .color(rgb(t.text_dim)),
                    );
                }
            });

            ui.add_space(10.0_f32);

            // Embedded OpenAI-compatible HTTP server
            section_card(ui, t, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Embedded OpenAI-Compatible Server")
                            .strong()
                            .color(rgb(t.text)),
                    );
                    if let Some(srv) = &state.embedded_server {
                        chip(ui, t, ChipKind::Done, &format!("Running at {}", srv.url()));
                    } else {
                        chip(ui, t, ChipKind::Idle, "Stopped");
                    }
                });
                ui.add_space(6.0_f32);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Host").color(rgb(t.text_dim)));
                    ui.allocate_ui(egui::vec2(140.0_f32, 32.0_f32), |ui| {
                        TextField::new(&mut state.ops_host, "Server host").show(ui, t);
                    });
                    ui.label(RichText::new("Port").color(rgb(t.text_dim)));
                    ui.allocate_ui(egui::vec2(90.0_f32, 32.0_f32), |ui| {
                        TextField::new(&mut state.ops_port, "Server port").show(ui, t);
                    });

                    if state.embedded_server.is_some() {
                        if Button::new(Kind::Danger, "Stop Server")
                            .show(ui, t, m)
                            .clicked()
                        {
                            if let Some(mut srv) = state.embedded_server.take() {
                                srv.stop();
                            }
                            state.push_toast("Embedded HTTP server stopped", now);
                        }
                    } else if Button::new(Kind::Primary, "Start Server")
                        .show(ui, t, m)
                        .clicked()
                    {
                        let port: u16 = state.ops_port.trim().parse().unwrap_or(8080);
                        let model_label = state
                            .loaded_model_path
                            .as_deref()
                            .or(state.ops_model_path.as_deref())
                            .and_then(|p| std::path::Path::new(p).file_name())
                            .and_then(|n| n.to_str())
                            .unwrap_or("newt-local")
                            .to_string();
                        match EmbeddedServer::start(
                            Arc::clone(&state.engine),
                            state.ops_host.trim(),
                            port,
                            model_label,
                        ) {
                            Ok(srv) => {
                                let url = srv.url();
                                state.embedded_server = Some(srv);
                                state.push_toast(format!("Serving on {url}"), now);
                            }
                            Err(e) => {
                                state.push_toast(format!("Failed to start server: {e}"), now);
                            }
                        }
                    }
                });

                if let Some(srv) = &state.embedded_server {
                    ui.add_space(6.0_f32);
                    ui.label(
                        RichText::new(format!(
                            "Endpoints: {}/health  |  {}/v1/models  |  {}/v1/chat/completions",
                            srv.url(),
                            srv.url(),
                            srv.url()
                        ))
                        .monospace()
                        .color(rgb(t.text_dim)),
                    );
                }
            });

            ui.add_space(10.0_f32);

            // External CLI-managed servers (~/.newt/state.json)
            section_card(ui, t, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("External Managed Servers (~/.newt/state.json)")
                            .strong()
                            .color(rgb(t.text)),
                    );
                    if Button::new(Kind::Ghost, "Refresh Probes")
                        .show(ui, t, m)
                        .clicked()
                    {
                        state.worker.spawn_refresh_external_servers();
                    }
                });
                ui.add_space(6.0_f32);
                if state.external_servers.is_empty() {
                    ui.label(
                        RichText::new("No external newt-managed llama-server processes detected.")
                            .color(rgb(t.text_dim)),
                    );
                } else {
                    let mut stop_pid = None;
                    for srv in &state.external_servers {
                        ui.horizontal_wrapped(|ui| {
                            chip(
                                ui,
                                t,
                                if srv.healthy {
                                    ChipKind::Done
                                } else if srv.alive {
                                    ChipKind::Working
                                } else {
                                    ChipKind::Blocked
                                },
                                if srv.healthy {
                                    "Healthy"
                                } else if srv.alive {
                                    "Starting"
                                } else {
                                    "Stopped"
                                },
                            );
                            ui.label(
                                RichText::new(format!(
                                    "PID {} · {} · {}",
                                    srv.pid, srv.model_name, srv.url
                                ))
                                .color(rgb(t.text)),
                            );
                            if srv.alive && Button::new(Kind::Danger, "Stop").show(ui, t, m).clicked() {
                                stop_pid = Some(srv.pid);
                            }
                        });
                    }
                    if let Some(pid) = stop_pid {
                        state.worker.spawn_stop_external_server(pid);
                    }
                }
            });

            ui.add_space(10.0_f32);

            // Live log tail
            section_card(ui, t, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Live Engine & Server Logs").strong().color(rgb(t.text)));
                    ui.allocate_ui(egui::vec2(200.0_f32, 28.0_f32), |ui| {
                        TextField::search(&mut state.log_filter, "Filter logs")
                            .hint("Filter log lines...")
                            .show(ui, t);
                    });
                });
                ui.add_space(6.0_f32);
                let mut lines = state.engine.recent_logs(80);
                if let Some(srv) = &state.embedded_server {
                    lines.extend(srv.recent_logs(40));
                }
                let needle = state.log_filter.trim().to_ascii_lowercase();
                if lines.is_empty() {
                    ui.label(RichText::new("(no logs yet)").monospace().color(rgb(t.text_dim)));
                } else {
                    for line in lines.iter().rev().take(60).rev() {
                        if !needle.is_empty() && !line.to_ascii_lowercase().contains(&needle) {
                            continue;
                        }
                        ui.label(
                            RichText::new(line)
                                .monospace()
                                .color(rgb(t.terminal_text)),
                        );
                    }
                }
            });
        });
}
