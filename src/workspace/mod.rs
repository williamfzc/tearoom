//! Tauri-free workspace command surface shared by `tearoom-app` and `tearoom server`.
//! Wraps Format-6 Store reads, CLI-backed mutations, and `hc` panel status probes.
pub mod agent_discovery;
pub mod blocked_panels;
pub mod bot_commands;
pub mod cli_runner;
pub mod dashboard;
mod dashboard_cards;
pub mod link_preview;
mod link_preview_html;
pub mod project_commands;
pub mod queue_commands;
pub mod runtime_commands;
pub mod scoped_files;
pub mod task_commands;
pub mod terminal_target;
pub mod wake_commands;
pub mod worker_commands;
