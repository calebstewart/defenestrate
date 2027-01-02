//! What the little app copies and pastes, as any app would.

use super::{LittleApp, State};
use std::{
    fs,
    fs::File,
    io::{PipeReader, Read, Write, pipe},
    os::fd::{AsFd, OwnedFd},
    thread,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
    globals::GlobalList,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
    zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
    zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
    zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
};

pub struct Copies {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    primary: ZwpPrimarySelectionDeviceManagerV1,
    primary_device: ZwpPrimarySelectionDeviceV1,
    /// For copying without a window.
    control: ExtDataControlManagerV1,
    control_device: ExtDataControlDeviceV1,
    /// What it copied last, by type.
    has: Vec<(String, Vec<u8>)>,
    source: Option<WlDataSource>,
    /// Whoever pastes something of it waits for good.
    mute: bool,
    waiting: Vec<OwnedFd>,
    /// It never reads from these.
    unread: Vec<PipeReader>,
    /// What others have on offer, and what would be pasted now.
    offers: Vec<(WlDataOffer, Vec<String>)>,
    offer: Option<WlDataOffer>,
}

impl Copies {
    pub fn new(globals: &GlobalList, handle: &QueueHandle<State>, seat: &WlSeat) -> Copies {
        let manager: WlDataDeviceManager = globals.bind(handle, 3..=3, ()).unwrap();
        let primary: ZwpPrimarySelectionDeviceManagerV1 = globals.bind(handle, 1..=1, ()).unwrap();
        let control: ExtDataControlManagerV1 = globals.bind(handle, 1..=1, ()).unwrap();
        Copies {
            control_device: control.get_data_device(seat, handle, ()),
            control,
            device: manager.get_data_device(seat, handle, ()),
            manager,
            primary_device: primary.get_device(seat, handle, ()),
            primary,
            has: Vec::new(),
            source: None,
            mute: false,
            waiting: Vec::new(),
            unread: Vec::new(),
            offers: Vec::new(),
            offer: None,
        }
    }
}

impl LittleApp {
    /// Cues about copying, if this is one:
    ///
    /// - `copy TYPE WHAT [TYPE WHAT]...`: each may be `@FILE`, for what is in there
    /// - `copy`: it has nothing any more
    /// - `mark WHAT`: as text, for the middle button
    /// - `slip WHAT`: copy this text as `wl-copy` does, wherever the keyboard is
    /// - `mute`: it lets anybody wait who pastes what it has
    /// - `paste TYPE [FILE]`: write down what that is, or put it in a file
    /// - `ask TYPE`: paste, but never read it
    /// - `offered`: write down what there is to paste
    pub(super) fn copies(&mut self, words: &[&str]) -> bool {
        let handle = self.queue.handle();
        let serial = self.state.entered;
        let state = &mut self.state;
        let copies = &mut state.copies;
        match words {
            ["copy"] => copies.device.set_selection(None, serial),
            ["copy", parts @ ..] => {
                let (parts, []) = parts.as_chunks::<2>() else {
                    return false;
                };
                let source = copies.manager.create_data_source(&handle, ());
                copies.has = (parts.iter())
                    .map(|[kind, what]| {
                        source.offer((*kind).into());
                        let what = match what.strip_prefix('@') {
                            Some(file) => fs::read(file).unwrap(),
                            None => what.as_bytes().to_vec(),
                        };
                        ((*kind).into(), what)
                    })
                    .collect();
                copies.device.set_selection(Some(&source), serial);
                copies.source = Some(source);
            }
            ["mark", what] => {
                let source = copies.primary.create_source(&handle, ());
                source.offer("text/plain".into());
                copies.has = vec![("text/plain".into(), what.as_bytes().to_vec())];
                copies.primary_device.set_selection(Some(&source), serial);
            }
            ["slip", what] => {
                let source = copies.control.create_data_source(&handle, ());
                source.offer("text/plain".into());
                copies.has = vec![("text/plain".into(), what.as_bytes().to_vec())];
                copies.control_device.set_selection(Some(&source));
            }
            ["mute"] => copies.mute = true,
            ["paste", kind, to @ ..] => {
                let mut log = state.log.try_clone().unwrap();
                let Some(mut from) = copies.ask(kind) else {
                    state.say("nothing to paste".into());
                    return true;
                };
                let (kind, to) = (kind.to_string(), to.first().map(|to| to.to_string()));
                // What it pastes may be its own.
                thread::spawn(move || {
                    let mut all = Vec::new();
                    from.read_to_end(&mut all).unwrap();
                    let what = match to {
                        Some(to) => {
                            fs::write(&to, all).unwrap();
                            to
                        }
                        None => format!("{:?}", String::from_utf8_lossy(&all)),
                    };
                    // At once, as somebody may be reading it.
                    let line = format!("pasted {kind} {what}\n");
                    log.write_all(line.as_bytes()).unwrap();
                });
            }
            ["ask", kind] => {
                let from = copies.ask(kind).expect("nothing to paste");
                copies.unread.push(from);
            }
            ["offered"] => {
                let offer = copies.offer.as_ref();
                let mut all = copies.offers.iter();
                let kinds = offer.and_then(|offer| all.find(|(other, _)| other == offer));
                let kinds = kinds.map_or("nothing".into(), |(_, kinds)| kinds.join(" "));
                state.say(format!("offered {kinds}"));
            }
            _ => return false,
        }
        true
    }
}

impl Copies {
    fn ask(&self, kind: &str) -> Option<PipeReader> {
        let (from, to) = pipe().unwrap();
        self.offer.as_ref()?.receive(kind.into(), to.as_fd());
        Some(from)
    }
}

impl State {
    fn give(&mut self, kind: &str, to: OwnedFd) {
        self.say(format!("gave {kind}"));
        if self.copies.mute {
            return self.copies.waiting.push(to);
        }
        let mut has = self.copies.has.iter();
        let what = has
            .find(|(has, _)| has == kind)
            .map(|(_, what)| what.clone());
        // Whoever reads that may be this very thread.
        thread::spawn(move || {
            let _ = File::from(to).write_all(&what.unwrap_or_default());
        });
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut State,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => state.give(&mime_type, fd),
            wl_data_source::Event::Cancelled => {
                source.destroy();
                state.copies.source.take_if(|own| own == source);
                state.say("its copy is no longer wanted".into());
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ZwpPrimarySelectionSourceV1,
        event: zwp_primary_selection_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let zwp_primary_selection_source_v1::Event::Send { mime_type, fd } = event {
            state.give(&mime_type, fd);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut State,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => state.copies.offers.push((id, Vec::new())),
            wl_data_device::Event::Selection { id } => {
                state.copies.offers.retain(|(offer, _)| {
                    let stays = Some(offer) == id.as_ref();
                    if !stays {
                        offer.destroy();
                    }
                    stays
                });
                state.copies.offer = id;
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut State,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event
            && let Some((_, kinds)) = (state.copies.offers.iter_mut()).find(|(o, _)| o == offer)
        {
            kinds.push(mime_type);
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for State {
    fn event(
        _: &mut State,
        _: &ZwpPrimarySelectionDeviceV1,
        _: zwp_primary_selection_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }

    event_created_child!(State, ZwpPrimarySelectionDeviceV1, [
        zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (ZwpPrimarySelectionOfferV1, ()),
    ]);
}

delegate_noop!(State: ignore WlDataDeviceManager);
delegate_noop!(State: ignore ZwpPrimarySelectionDeviceManagerV1);
delegate_noop!(State: ignore ZwpPrimarySelectionOfferV1);
delegate_noop!(State: ignore ExtDataControlManagerV1);
delegate_noop!(State: ignore ExtDataControlOfferV1);

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let ext_data_control_source_v1::Event::Send { mime_type, fd } = event {
            state.give(&mime_type, fd);
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        _: &mut State,
        _: &ExtDataControlDeviceV1,
        _: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }

    event_created_child!(State, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}
