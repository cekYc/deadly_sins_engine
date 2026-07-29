//! Event-driven automation systems.
//!
//! Automation graphs are derived from loaded world blocks. They are deliberately
//! kept separate from persistent block state so they can be discarded when a
//! chunk unloads and rebuilt when that chunk becomes active again.

pub mod electrical;
pub mod machines;
pub mod mechanical;
pub mod pipe;
pub mod sources;

pub use electrical::*;
pub use machines::*;
pub use mechanical::*;
pub use pipe::*;
pub use sources::*;
