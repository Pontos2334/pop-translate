//! Pop Translate's Rust core. No Python, GTK, or UI runtime is needed by the backend.
pub mod cli;
pub mod config;
pub mod history;
pub mod prompts;

pub mod api;
pub mod desktop;
pub mod service;
pub mod state;

#[cfg(feature = "gui")]
extern crate gpui_kit as gpui;
pub mod integrations;
#[cfg(feature = "gui")]
mod screenshot_preview;
#[cfg(feature = "gui")]
pub mod ui;
