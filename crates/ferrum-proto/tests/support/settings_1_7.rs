//! The message protocol 1.7 adds (settings), for the golden bytes of `golden.rs`.

use ferrum_proto::ClientMessage;

/// The client message of 1.7.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    vec![("reload_settings", ClientMessage::ReloadSettings)]
}
