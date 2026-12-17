//! Cmd/Ctrl+K Command Palette entries and action dispatch.

use bevy_ui_app::kit::icons::Icon;
use bevy_ui_app::kit::palette::Entry;

use crate::state::{AppState, View};

#[derive(Debug, Clone)]
pub enum PaletteAction {
    SwitchView(View),
    ToggleSidebar,
    OpenAppearance,
    OpenShortcuts,
    RefreshModels,
    NewChat,
    ChatWithModel(String),
    InspectModel(String),
    StopServer,
}

pub fn build_palette(state: &AppState) -> (Vec<Entry>, Vec<PaletteAction>) {
    let mut entries = vec![
        Entry::new(
            Icon::List,
            "View: Models",
            "Local GGUFs & hardware fit",
            "1",
        ),
        Entry::new(Icon::Play, "View: Chat", "In-process streaming chat", "2"),
        Entry::new(
            Icon::Search,
            "View: Discover",
            "Starter catalog & Hugging Face",
            "3",
        ),
        Entry::new(
            Icon::Broom,
            "View: Doctor",
            "GGUF inspector & repairer",
            "4",
        ),
        Entry::new(
            Icon::Network,
            "View: Ops",
            "GPU telemetry, server & logs",
            "5",
        ),
        Entry::new(
            Icon::Plus,
            "New Chat Tab",
            "Start a fresh conversation",
            "Cmd+T",
        ),
        Entry::new(
            Icon::Sliders,
            "Appearance & Themes",
            "OS skin, light/dark, Newt themes",
            "Cmd+,",
        ),
        Entry::new(
            Icon::Sidebar,
            "Toggle Sidebar",
            "Collapse or expand sidebar",
            "Cmd+B",
        ),
        Entry::new(
            Icon::Check,
            "Refresh Local Models",
            "Rescan model directories & hardware",
            "Cmd+R",
        ),
        Entry::new(Icon::Gear, "Keyboard Shortcuts", "View all shortcuts", "?"),
    ];
    let mut actions = vec![
        PaletteAction::SwitchView(View::Models),
        PaletteAction::SwitchView(View::Chat),
        PaletteAction::SwitchView(View::Discover),
        PaletteAction::SwitchView(View::Doctor),
        PaletteAction::SwitchView(View::Ops),
        PaletteAction::NewChat,
        PaletteAction::OpenAppearance,
        PaletteAction::ToggleSidebar,
        PaletteAction::RefreshModels,
        PaletteAction::OpenShortcuts,
    ];

    if state.embedded_server.is_some() {
        entries.push(Entry::new(
            Icon::NetworkSlash,
            "Stop Embedded HTTP Server",
            "Shut down local OpenAI-compatible server",
            "",
        ));
        actions.push(PaletteAction::StopServer);
    }

    for model in state.models.iter().take(12) {
        entries.push(Entry::new(
            Icon::Play,
            &format!("Chat: {}", model.name),
            &format!("{} · {}", model.info.quant_label, model.fit.verdict.badge()),
            "",
        ));
        actions.push(PaletteAction::ChatWithModel(model.path.clone()));

        entries.push(Entry::new(
            Icon::Broom,
            &format!("Inspect: {}", model.name),
            "Open in GGUF Doctor",
            "",
        ));
        actions.push(PaletteAction::InspectModel(model.path.clone()));
    }

    (entries, actions)
}
