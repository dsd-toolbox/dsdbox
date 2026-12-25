//! dsdbox core: the engines and the job queue behind every shell (Tauri, terminal).
//!
//! No UI types. Work runs on worker threads and reports through [`Event`]s; a cancel flag
//! stops a job at its next progress call. See `API.md`.

#![deny(unsafe_code)]

pub mod added_converters;
pub mod converters;
pub mod core;
pub mod engine;
pub mod history;
pub mod launch;
pub mod login;
pub mod model;
pub mod mount;
pub mod sacdfs;
pub mod settings;
pub mod support_log;
pub mod words;

pub use crate::added_converters::{AddedCheck, AddedConverters, AddedList, ToolKind};
pub use crate::converters::{Converter, ConverterSearch, InstallStep, ReadsDsf};
/// Whether this build can play a track (cargo feature `listen`).
pub const CAN_LISTEN: bool = cfg!(feature = "listen");

pub use crate::core::{default_output_dir, output_dir_in, Core};
pub use crate::engine::lookup::{key_iso as lookup_key_iso, key_ps3 as lookup_key_ps3};
pub use crate::engine::ps3::{check_address as check_ps3_address, Ps3Backend, SacdPs3};
pub use crate::engine::tags::Tags;
pub use crate::engine::{Ctx, EngineError, EngineOutput};
pub use crate::history::{Run, RunHistory, RunList};
pub use crate::login::LoginEntry;
pub use crate::model::*;
pub use crate::mount::{Mount, MountNeeds, MountPhase, MountSpec, MountStatus};
pub use crate::sacdfs::{SacdfsOption, SacdfsSearch, SacdfsState};
