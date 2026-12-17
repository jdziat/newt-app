//! View 2: Live Streaming Chat — multi-tab sessions, markdown + code highlight, collapsible `<think>`, tok/s telemetry.

use bevy_ui_app::core::tokens::Tokens;
use bevy_ui_app::egui::{self, CornerRadius, RichText, Ui};
use bevy_ui_app::kit::button::{Button, Kind, Motion, State as BtnState};
use bevy_ui_app::kit::chip::{ChipKind, chip};
use bevy_ui_app::kit::markdown;
use bevy_ui_app::kit::pane::rgb;
use newt_engine::{ChatMessage, ChatStreamRequest};

use crate::state::AppState;
use crate::views::section_card;

pub fn draw(ui: &mut Ui, t: &Tokens, m: Motion, state: &mut AppState, now: f64) {
    // Session tab bar + active model selector
    ui.horizontal_wrapped(|ui| {
        let mut switch_to = None;
        let mut close_tab = None;
        let tab_count = state.tabs.len();
        for tab in &state.tabs {
            let kind = if tab.id == state.active_tab_id {
                Kind::Primary
            } else {
                Kind::Ghost
            };
            let label = if tab.streaming {
                format!("{} *", tab.title)
            } else {
                tab.title.clone()
            };
            if Button::new(kind, &label).show(ui, t, m).clicked() {
                switch_to = Some(tab.id);
            }
            if tab_count > 1 && Button::new(Kind::Ghost, "x").show(ui, t, m).clicked() {
                close_tab = Some(tab.id);
            }
        }
        if Button::new(Kind::Secondary, "+ Chat")
            .show(ui, t, m)
            .clicked()
        {
            state.new_chat_tab();
        }
        if let Some(id) = switch_to {
            state.active_tab_id = id;
        }
        if let Some(id) = close_tab {
            state.tabs.retain(|tab| tab.id != id);
            if state.active_tab_id == id
                && let Some(first) = state.tabs.first()
            {
                state.active_tab_id = first.id;
            }
        }

        ui.separator();

        // Model status & quick load
        if let Some(loading) = &state.loading_model_path {
            let leaf = leaf_name(loading);
            chip(ui, t, ChipKind::Working, &format!("Loading {leaf}..."));
        } else if let Some(loaded) = &state.loaded_model_path {
            let leaf = leaf_name(loaded);
            chip(ui, t, ChipKind::Done, leaf);
            if Button::new(Kind::Ghost, "Unload").show(ui, t, m).clicked() {
                state.engine.unload_session();
                state.loaded_model_path = None;
            }
        } else if let Some(sel) = state.selected_model_path.clone() {
            let leaf = leaf_name(&sel).to_string();
            if Button::new(Kind::Primary, &format!("Load {leaf}"))
                .show(ui, t, m)
                .clicked()
            {
                state.start_loading_model(sel);
            }
        } else {
            chip(ui, t, ChipKind::Neutral, "No model selected");
        }

        if Button::new(
            if state.chat_settings_open {
                Kind::Primary
            } else {
                Kind::Ghost
            },
            "Sampling",
        )
        .show(ui, t, m)
        .clicked()
        {
            state.chat_settings_open = !state.chat_settings_open;
        }
    });

    // Optional inline sampling & system prompt drawer
    if state.chat_settings_open {
        ui.add_space(6.0_f32);
        section_card(ui, t, |ui| {
            if let Some(tab) = state.active_tab_mut() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Temp").color(rgb(t.text_dim)));
                    ui.add(
                        egui::Slider::new(&mut tab.temperature, 0.0_f32..=2.0_f32).step_by(0.05),
                    );
                    ui.label(RichText::new("Top-P").color(rgb(t.text_dim)));
                    ui.add(egui::Slider::new(&mut tab.top_p, 0.1_f32..=1.0_f32).step_by(0.05));
                    ui.label(RichText::new("Max tokens").color(rgb(t.text_dim)));
                    ui.add(egui::DragValue::new(&mut tab.max_tokens).range(64..=32768));
                    ui.checkbox(&mut tab.enable_thinking, "Show <think>");
                });
                ui.add_space(4.0_f32);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("System prompt:").color(rgb(t.text_dim)));
                    ui.add(
                        egui::TextEdit::singleline(&mut tab.system_prompt)
                            .desired_width(ui.available_width())
                            .hint_text("Optional system instruction..."),
                    );
                });
            }
        });
    }

    ui.add_space(8.0_f32);

    // Chat transcript area
    let composer_reserve = 112.0_f32;
    let transcript_h = (ui.available_height() - composer_reserve).max(120.0_f32);
    let mut open_link_toast: Option<String> = None;

    ui.allocate_ui(egui::vec2(ui.available_width(), transcript_h), |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("chat-scroll", state.active_tab_id))
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let Some(tab) = state.active_tab_mut() else {
                    return;
                };
                if tab.messages.is_empty() && !tab.streaming {
                    section_card(ui, t, |ui| {
                        ui.label(
                            RichText::new("Start a local conversation")
                                .strong()
                                .color(rgb(t.text)),
                        );
                        ui.add_space(4.0_f32);
                        ui.label(
                            RichText::new("Everything runs in-process via libllama with live markdown, code highlighting, and collapsible reasoning.")
                                .color(rgb(t.text_dim)),
                        );
                    });
                }

                for (idx, msg) in tab.messages.iter().enumerate() {
                    let is_user = msg.role == "user";
                    let fill = if is_user { t.input } else { t.panel_top };
                    egui::Frame::NONE
                        .fill(rgb(fill))
                        .stroke(egui::Stroke::new(1.0_f32, rgb(t.border)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(if is_user { "You" } else { "Newt" })
                                        .strong()
                                        .color(if is_user { rgb(t.accent) } else { rgb(t.text) }),
                                );
                                if !is_user && msg.completion_tokens > 0 {
                                    ui.label(
                                        RichText::new(format!(
                                            "{:.1} tok/s · {} tok · {:.2}s",
                                            msg.tok_per_sec, msg.completion_tokens, msg.elapsed_sec
                                        ))
                                        .color(rgb(t.text_dim)),
                                    );
                                }
                            });

                            if !msg.thinking.is_empty() {
                                ui.add_space(4.0_f32);
                                let expanded = tab.expanded_thinking.entry(idx).or_insert(false);
                                let toggle_label = if *expanded {
                                    "Hide reasoning"
                                } else {
                                    "Show reasoning"
                                };
                                if ui.small_button(toggle_label).clicked() {
                                    *expanded = !*expanded;
                                }
                                if *expanded {
                                    egui::Frame::NONE
                                        .fill(rgb(t.app_bg))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(&msg.thinking)
                                                    .italics()
                                                    .color(rgb(t.text_dim)),
                                            );
                                        });
                                }
                            }

                            ui.add_space(4.0_f32);
                            let mut on_link = |url: &str| {
                                open_link_toast = Some(format!("Link: {url}"));
                            };
                            let _ = markdown::show(ui, t, &msg.content, &mut on_link);
                        });
                    ui.add_space(8.0_f32);
                }

                if tab.streaming {
                    section_card(ui, t, |ui| {
                        ui.horizontal(|ui| {
                            chip(ui, t, ChipKind::Working, "Generating...");
                        });
                        if !tab.streaming_thinking.is_empty() {
                            ui.add_space(4.0_f32);
                            ui.label(
                                RichText::new(&tab.streaming_thinking)
                                    .italics()
                                    .color(rgb(t.text_dim)),
                            );
                        }
                        if !tab.streaming_content.is_empty() {
                            ui.add_space(4.0_f32);
                            let mut on_link = |_url: &str| {};
                            let _ = markdown::show(ui, t, &tab.streaming_content, &mut on_link);
                        }
                    });
                }
            });
    });

    if let Some(msg) = open_link_toast {
        state.push_toast(msg, now);
    }

    ui.add_space(8.0_f32);

    // Composer bar
    let mut trigger_send = false;
    let mut trigger_stop = false;
    let mut trigger_clear = false;

    section_card(ui, t, |ui| {
        let streaming = state.active_tab().is_some_and(|tab| tab.streaming);
        if let Some(tab) = state.active_tab_mut() {
            let edit = ui.add(
                egui::TextEdit::multiline(&mut tab.draft)
                    .desired_rows(2)
                    .desired_width(ui.available_width())
                    .hint_text("Ask anything... (Cmd/Ctrl+Enter to send)"),
            );
            if edit.has_focus()
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
                && !streaming
            {
                trigger_send = true;
            }
        }
        ui.add_space(6.0_f32);
        ui.horizontal(|ui| {
            if streaming {
                if Button::new(Kind::Danger, "Stop").show(ui, t, m).clicked() {
                    trigger_stop = true;
                }
            } else {
                let can_send = state
                    .active_tab()
                    .is_some_and(|tab| !tab.draft.trim().is_empty());
                let send_btn = Button::new(Kind::Primary, "Send");
                let send_btn = if can_send {
                    send_btn
                } else {
                    send_btn.state(BtnState::Disabled)
                };
                if send_btn.show(ui, t, m).clicked() {
                    trigger_send = true;
                }
            }
            if Button::new(Kind::Ghost, "Clear").show(ui, t, m).clicked() {
                trigger_clear = true;
            }
        });
    });

    if trigger_stop {
        state.engine.cancel_chat();
    }
    if trigger_clear && let Some(tab) = state.active_tab_mut() {
        tab.messages.clear();
        tab.expanded_thinking.clear();
    }
    if trigger_send {
        // Ensure a model is loaded if native engine is active
        if state.loaded_model_path.is_none() && newt_sys_is_native(state) {
            state.push_toast("Load a model first before sending a chat message", now);
            return;
        }
        let tab_id = state.active_tab_id;
        let req_opt = if let Some(tab) = state.active_tab_mut() {
            let text = tab.draft.trim().to_string();
            if text.is_empty() {
                None
            } else {
                tab.draft.clear();
                tab.messages.push(ChatMessage {
                    role: "user".into(),
                    content: text,
                    thinking: String::new(),
                    tok_per_sec: 0.0,
                    completion_tokens: 0,
                    elapsed_sec: 0.0,
                });
                let mut messages = Vec::new();
                if !tab.system_prompt.trim().is_empty() {
                    messages.push(ChatMessage {
                        role: "system".into(),
                        content: tab.system_prompt.trim().to_string(),
                        thinking: String::new(),
                        tok_per_sec: 0.0,
                        completion_tokens: 0,
                        elapsed_sec: 0.0,
                    });
                }
                messages.extend(tab.messages.clone());
                tab.streaming = true;
                tab.streaming_content.clear();
                tab.streaming_thinking.clear();
                Some(ChatStreamRequest {
                    messages,
                    temperature: tab.temperature,
                    top_p: tab.top_p,
                    min_p: 0.05_f32,
                    max_tokens: tab.max_tokens,
                    enable_thinking: tab.enable_thinking,
                })
            }
        } else {
            None
        };
        if let Some(req) = req_opt {
            state.worker.spawn_stream_chat(tab_id, req);
        }
    }
}

fn newt_sys_is_native(state: &AppState) -> bool {
    state.engine.backend_label().starts_with("native")
}

fn leaf_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}
