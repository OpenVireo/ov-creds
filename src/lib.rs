//! ov-creds keeps git, Docker and SSH credentials in an OpenVireo vault.
//!
//! This is the code for the "Build ov-creds" tutorial:
//! <https://developer.openvireo.com/tutorials/ov-creds/>

#![forbid(unsafe_code)]

pub mod cache;
pub mod creds;
pub mod git;
pub mod host;
pub mod prompt;
pub mod session;
pub mod setup;
pub mod store;
