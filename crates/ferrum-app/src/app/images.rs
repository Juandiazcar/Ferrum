//! The images of the windows (protocol 1.6): they share one limit, and their pixels come one
//! request at a time. The daemon remembers one request of a connection, the last, so one is under
//! way in the process however many windows ask (`docs/03` §3.4), and its answer goes to the window
//! that asked.

use std::collections::VecDeque;

use ferrum_proto::{ClientMessage, DaemonMessage};

use super::App;

/// The windows' requests, the one under way first. Each window waits for its answer before it
/// asks again, so there are as many as windows.
#[derive(Debug, Default)]
pub(super) struct Requests(VecDeque<(u32, ClientMessage)>);

impl Requests {
    /// Takes the request of the window `number`; whether to send it now.
    fn ask(&mut self, number: u32, request: ClientMessage) -> bool {
        self.0.push_back((number, request));
        self.0.len() == 1
    }

    /// The number of the window that asked for `message`; `None` when it answers no request.
    fn answered(&mut self, message: &DaemonMessage) -> Option<u32> {
        let DaemonMessage::ImageData { session_id, image, offset, .. } = *message else {
            return None;
        };
        let asked = ClientMessage::GetImage { session_id, image, offset };
        self.0.pop_front_if(|(_, request)| *request == asked).map(|(number, _)| number)
    }

    fn next(&self) -> Option<&ClientMessage> {
        self.0.front().map(|(_, request)| request)
    }

    /// A new connection: the daemon knows of no request.
    pub(super) fn restart(&mut self) {
        self.0.clear();
    }
}

impl App {
    /// The windows that show images hold them within one limit together (`docs/03` §2).
    pub(super) fn share_images(&mut self) {
        let parked = self.others.iter().filter_map(|other| other.window.as_ref());
        let windows = self.window.iter().chain(parked).filter(|w| w.view.image_bytes() > 0).count();
        self.split_images(windows);
    }

    /// Before a window gets its first images, the others give up its part.
    pub(super) fn make_room(&mut self, message: &DaemonMessage) {
        let DaemonMessage::Images { session_id, placements, .. } = message else { return };
        if self.others.is_empty() || placements.as_slice().is_empty() {
            return;
        }
        let mut windows = 0;
        let parked = self.others.iter().filter_map(|other| other.window.as_ref());
        for window in self.window.iter().chain(parked) {
            let gets_some = window.view.pane_view(*session_id).is_some();
            windows += usize::from(gets_some || window.view.image_bytes() > 0);
        }
        self.split_images(windows);
    }

    fn split_images(&mut self, windows: usize) {
        let own = self.window.as_mut().map(|window| (window, &mut self.actions));
        let parked = self.others.iter_mut().filter_map(|other| {
            let super::windows::Parked { window, actions, .. } = other;
            Some((window.as_mut()?, actions))
        });
        for (window, actions) in own.into_iter().chain(parked) {
            window.view.share_images(windows, actions);
        }
    }

    /// Sends what the window in hand tells or asks about images, a request in its turn.
    pub(super) fn image_request(&mut self, message: &ClientMessage) {
        let is_request = matches!(message, ClientMessage::GetImage { .. });
        if is_request && self.state.is_frozen {
            return; // it would not be sent, and no answer would let the next one go
        }
        if !is_request || self.image_requests.ask(self.number, message.clone()) {
            self.send(message);
        }
    }

    /// Hands a piece of an image to the window that asked for it, if it is still open, and sends
    /// the next request.
    pub(super) fn image_piece(&mut self, message: &DaemonMessage) {
        let Some(number) = self.image_requests.answered(message) else { return };
        if let Some(next) = self.image_requests.next().cloned() {
            self.send(&next);
        }
        if self.number == number {
            self.apply_to_view(message);
        } else if let Some(index) = self.others.iter().position(|other| other.number == number) {
            self.with_parked(index, |app| app.apply_to_view(message));
        }
    }
}

#[cfg(test)]
mod tests;
