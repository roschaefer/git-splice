//! git-splice's code, for the `git-splice` binary and for check-drawing, which
//! checks drawings against what it does.

pub mod args;
pub mod clone;
pub mod context;
pub mod diff;
pub mod execution;
pub mod fetch;
pub mod help;
pub mod init;
pub mod key;
pub mod lfs;
pub mod log;
pub mod merge;
pub mod message;
pub mod pager;
pub mod pull;
pub mod push;
pub mod rebuild;
mod rebuild_cache;
pub mod repo;
pub mod state;
pub mod status;
#[cfg(test)]
mod test_support;
mod trace;
pub mod tree;
pub mod util;
