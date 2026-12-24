//! What the two programs of `ferrum-app` share: the updater (`FR-DIST-002`). `ferrum` starts a
//! check and hands over to a staged update; `ferrum-update` does the rest, so neither the HTTPS
//! code nor what it needs in memory is ever part of `ferrum` (ADR 0030).

#![forbid(unsafe_code)]

pub mod update;
