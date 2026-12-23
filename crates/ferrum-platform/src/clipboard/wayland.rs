//! The Wayland selections through the data-control protocols, which work without a focused surface:
//! `ext-data-control-v1`, else `wlr-data-control-unstable-v1`. The compositor announces who offers
//! what ([`offers`]); the contents go between programs through pipes ([`pipes`]). Both are tested
//! without a compositor; `link` is the real connection.

mod offers;
mod pipes;

#[cfg(target_os = "linux")]
mod link;
#[cfg(target_os = "linux")]
mod protocol;
#[cfg(target_os = "linux")]
mod waiting;

#[cfg(target_os = "linux")]
pub(super) use link::Wayland;
