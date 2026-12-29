//! 桌面最后目击扩展。图形资源只归采集与显示线程所有。
#![deny(unsafe_code)]
#[allow(unsafe_code)]
mod capture;
#[forbid(unsafe_code)]
mod common;
mod eval;
#[allow(unsafe_code)]
mod overlay;
mod runtime;
#[forbid(unsafe_code)]
mod tracker;
mod vision;
pub use common::PreviewFrame;
pub use eval::run_eval;
pub use runtime::{PreviewHandle, Runtime, Settings};
