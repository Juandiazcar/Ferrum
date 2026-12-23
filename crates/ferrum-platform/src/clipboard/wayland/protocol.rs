//! The two data-control protocols, which differ in their names only: the macro writes the event
//! handlers of each, and [`Device`] and [`Offer`] are what the rest uses of them.

use std::os::fd::BorrowedFd;

use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::ext::data_control::v1::client as ext_client;
use wayland_protocols_wlr::data_control::v1::client as wlr_client;

use super::link::State;
use crate::clipboard::Board;

/// The clipboard of a seat.
pub(super) trait Device: Send {
    /// Puts a source that offers `mimes` on `board`; the source's id.
    fn offer(&self, board: Board, mimes: &[&str], queue: &QueueHandle<State>) -> ObjectId;
}

/// What another program offers.
pub(super) trait Offer: Send {
    /// Asks its owner to write it as `mime` to `pipe`.
    fn receive(&self, mime: &str, pipe: BorrowedFd<'_>);
    /// It is over.
    fn destroy(&self);
}

/// The clipboard of `seat`, by the first protocol the compositor has.
pub(super) fn device(
    globals: &GlobalList,
    queue: &QueueHandle<State>,
    seat: &WlSeat,
) -> Option<Box<dyn Device>> {
    ext::device(globals, queue, seat).or_else(|| wlr::device(globals, queue, seat))
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _registry: &WlRegistry,
        _event: <WlRegistry as Proxy>::Event,
        _data: &GlobalListContents,
        _connection: &Connection,
        _queue: &QueueHandle<Self>,
    ) {
        // Globals that come and go later are not used.
    }
}

delegate_noop!(State: ignore WlSeat);

/// The module `$name` with the handlers of `$protocol`, bound at `$versions`.
macro_rules! data_control {
    (
        $name:ident, $protocol:ident, $versions:expr,
        $manager_module:ident::$manager:ident, $device_module:ident::$device:ident,
        $offer_module:ident::$offer:ident, $source_module:ident::$source:ident
    ) => {
        mod $name {
            use std::os::fd::BorrowedFd;

            use wayland_client::backend::ObjectId;
            use wayland_client::globals::GlobalList;
            use wayland_client::protocol::wl_seat::WlSeat;
            use wayland_client::{
                Connection, Dispatch, Proxy as _, QueueHandle, delegate_noop, event_created_child,
            };

            use super::$protocol::$device_module::{self, $device};
            use super::$protocol::$manager_module::$manager;
            use super::$protocol::$offer_module::{self, $offer};
            use super::$protocol::$source_module::{self, $source};
            use super::{Device, Offer, State};
            use crate::clipboard::Board;

            struct Seat {
                manager: $manager,
                device: $device,
            }

            pub(super) fn device(
                globals: &GlobalList,
                queue: &QueueHandle<State>,
                seat: &WlSeat,
            ) -> Option<Box<dyn Device>> {
                let manager: $manager = globals.bind(queue, $versions, ()).ok()?;
                let device = manager.get_data_device(seat, queue, ());
                Some(Box::new(Seat { manager, device }))
            }

            impl Device for Seat {
                fn offer(
                    &self,
                    board: Board,
                    mimes: &[&str],
                    queue: &QueueHandle<State>,
                ) -> ObjectId {
                    let source = self.manager.create_data_source(queue, ());
                    for mime in mimes {
                        source.offer((*mime).to_owned());
                    }
                    match board {
                        Board::Clipboard => self.device.set_selection(Some(&source)),
                        Board::Primary => self.device.set_primary_selection(Some(&source)),
                    }
                    source.id()
                }
            }

            impl Offer for $offer {
                fn receive(&self, mime: &str, pipe: BorrowedFd<'_>) {
                    self.receive(mime.to_owned(), pipe);
                }

                fn destroy(&self) {
                    self.destroy();
                }
            }

            delegate_noop!(State: ignore $manager);

            impl Dispatch<$device, ()> for State {
                fn event(
                    state: &mut Self,
                    _device: &$device,
                    event: $device_module::Event,
                    _data: &(),
                    _connection: &Connection,
                    _queue: &QueueHandle<Self>,
                ) {
                    use $device_module::Event;
                    match event {
                        Event::DataOffer { id } => state.offers.announce(id.id(), Box::new(id)),
                        Event::Selection { id } => {
                            state.select(Board::Clipboard, id.map(|id| id.id()).as_ref());
                        }
                        Event::PrimarySelection { id } => {
                            state.select(Board::Primary, id.map(|id| id.id()).as_ref());
                        }
                        Event::Finished => state.is_finished = true,
                        _ => {}
                    }
                }

                event_created_child!(State, $device, [
                    $device_module::EVT_DATA_OFFER_OPCODE => ($offer, ()),
                ]);
            }

            impl Dispatch<$offer, ()> for State {
                fn event(
                    state: &mut Self,
                    offer: &$offer,
                    event: $offer_module::Event,
                    _data: &(),
                    _connection: &Connection,
                    _queue: &QueueHandle<Self>,
                ) {
                    if let $offer_module::Event::Offer { mime_type } = event {
                        state.offers.describe(&offer.id(), &mime_type);
                    }
                }
            }

            impl Dispatch<$source, ()> for State {
                fn event(
                    state: &mut Self,
                    source: &$source,
                    event: $source_module::Event,
                    _data: &(),
                    _connection: &Connection,
                    _queue: &QueueHandle<Self>,
                ) {
                    match event {
                        $source_module::Event::Send { mime_type, fd } => {
                            state.asked(&source.id(), &mime_type, fd);
                        }
                        $source_module::Event::Cancelled => {
                            state.lose(&source.id());
                            source.destroy();
                        }
                        _ => {}
                    }
                }
            }
        }
    };
}

data_control!(
    ext,
    ext_client,
    1..=1,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::ExtDataControlSourceV1
);

// Version 2 adds the primary selection.
data_control!(
    wlr,
    wlr_client,
    1..=2,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1
);
