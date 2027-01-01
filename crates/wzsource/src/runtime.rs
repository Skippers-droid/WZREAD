//! Runtime module that re-exports compatibility engine types.
//!
//! This module provides backward compatibility for code that references
//! `crate::runtime::` paths. New code should use `crate::compat::` directly.

pub use crate::compat::aidoku;
pub use crate::compat::cjs;
pub use crate::compat::lnreader;
pub use crate::compat::paperback;
pub use crate::compat::source::{
    unsupported, BookInfo, Capabilities, ChapterInfo, EngineKind, ListItem, PageResult, SourceError,
    SourceId, SourceResult, SourceFuture, SourceRuntime,
};
pub use crate::compat::source::{registry, set_user_agent, user_agent};

/// Compatibility runtime module for backward compatibility.
pub mod compat {
    pub use crate::compat::compat::CompatRuntime;
}
