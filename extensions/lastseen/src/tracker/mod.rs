// 移植自 lastseen-rs/crates/tracker/src/lib.rs，来源与改动见扩展 NOTICE.md。
pub mod pipeline;
pub mod smoother;
#[path = "tracker.rs"]
mod targets;

pub use pipeline::{PipelineHandle, PipelineHandles, start_vision_pipeline};
pub use smoother::RenderSmoother;
pub use targets::MultiTargetTracker;
