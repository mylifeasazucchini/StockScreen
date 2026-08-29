//! ss-app — the egui/eframe desktop GUI.
//!
//! A thin shell over ss-core/ss-db (plan.md §5.3). The screen orchestration
//! (`backend`) and tooltip content (`tooltips`) are egui-free and unit-tested;
//! the egui rendering lives in `main.rs`.

pub mod backend;
pub mod tooltips;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
