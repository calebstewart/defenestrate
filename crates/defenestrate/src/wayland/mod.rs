//! What apps talk to: the Wayland protocols, as thin a layer over Smithay's
//! handling of them as will do.

use crate::app::{App, AppWindow};
use defenestrate_world::room::PIXELS_PER_METRE;
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        renderer::{ImportDma, glow::GlowRenderer, utils::on_commit_buffer_handler},
    },
    delegate_compositor, delegate_data_device, delegate_dmabuf, delegate_output,
    delegate_primary_selection, delegate_seat, delegate_shm, delegate_viewporter,
    delegate_xdg_decoration, delegate_xdg_shell,
    desktop::Window,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
            shell::server::xdg_toplevel::State,
        },
        wayland_server::{
            Client, DisplayHandle, Resource,
            backend::{ClientData, InvalidId},
            protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface,
        },
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        output::{OutputHandler, OutputManagerState},
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                set_data_device_focus,
            },
            primary_selection::{
                PrimarySelectionHandler, PrimarySelectionState, set_primary_focus,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        shm::{ShmHandler, ShmState},
        viewporter::ViewporterState,
    },
};

pub struct Protocols {
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    dmabuf: DmabufState,
    pub seat: SeatState<App>,
    data_device: DataDeviceState,
    primary_selection: PrimarySelectionState,
    // Held only to keep them on offer.
    _decoration: XdgDecorationState,
    _outputs: OutputManagerState,
    _viewporter: ViewporterState,
}

impl Protocols {
    pub fn new(display: &DisplayHandle, renderer: &GlowRenderer) -> Protocols {
        Protocols {
            compositor: CompositorState::new_v6::<App>(display),
            shell: XdgShellState::new::<App>(display),
            shm: ShmState::new::<App>(display, []),
            dmabuf: dmabuf(display, renderer),
            seat: SeatState::new(),
            data_device: DataDeviceState::new::<App>(display),
            primary_selection: PrimarySelectionState::new::<App>(display),
            _decoration: XdgDecorationState::new::<App>(display),
            _outputs: OutputManagerState::new_with_xdg_output::<App>(display),
            _viewporter: ViewporterState::new::<App>(display),
        }
    }
}

/// Let apps hand over GPU buffers, if the renderer can take them. Software
/// renderers have no device to name, and apps then use shared memory.
fn dmabuf(display: &DisplayHandle, renderer: &GlowRenderer) -> DmabufState {
    let mut state = DmabufState::new();
    let formats = renderer.dmabuf_formats();
    let device = EGLDevice::device_for_display(renderer.egl_context().display())
        .and_then(|device| device.try_get_render_node());
    match device {
        Ok(Some(node)) => match DmabufFeedbackBuilder::new(node.dev_id(), formats).build() {
            Ok(feedback) => {
                state.create_global_with_default_feedback::<App>(display, &feedback);
            }
            Err(error) => tracing::warn!("no GPU buffers for apps: {error}"),
        },
        Ok(None) => tracing::info!("no GPU device: apps will use shared memory"),
        Err(error) => tracing::info!("no GPU buffers for apps: {error}"),
    }
    state
}

#[derive(Default)]
pub struct ClientState {
    compositor: CompositorClientState,
}

impl ClientData for ClientState {}

impl CompositorHandler for App {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.protocols.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        let state = client.get_data::<ClientState>();
        &state.expect("every client is inserted with one").compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<App>(surface);
        if is_sync_subsurface(surface) {
            return;
        }
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let Some(index) = self.windows.iter().position(|w| is(&w.window, &root)) else {
            return;
        };
        let window = &mut self.windows[index];
        let before = window.window.geometry().size;
        window.window.on_commit();
        window.changed = true;
        let resized = window.window.geometry().size != before;
        self.stale = true;

        let window = self.windows[index].window.clone();
        if let Some(toplevel) = window.toplevel()
            && !toplevel.is_initial_configure_sent()
        {
            toplevel.send_configure();
        }
        self.announce_scale(&window);
        if resized {
            self.keep_snapped();
        }
    }
}

fn is(window: &Window, surface: &WlSurface) -> bool {
    window.toplevel().is_some_and(|t| t.wl_surface() == surface)
}

impl XdgShellHandler for App {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.protocols.shell
    }

    fn new_toplevel(&mut self, toplevel: ToplevelSurface) {
        let client = self.display.get_client(toplevel.wl_surface().id());
        let owner = client.and_then(|c| {
            let credentials = c.get_credentials(&self.display);
            credentials.map_err(|_| InvalidId)
        });
        let room = match owner {
            Ok(credentials) => self.room_of(credentials.pid),
            Err(_) => self.room.path.clone(),
        };
        let slot = self.free_slot(&room);
        let slots = &self.room.slots;
        let size = slots[slot.min(slots.len() - 1)].size * PIXELS_PER_METRE;
        toplevel.with_pending_state(|state| {
            state.size = Some((size.x.round() as i32, size.y.round() as i32).into());
            state.decoration_mode = Some(Mode::ServerSide);
            // Tiled windows fill their size exactly, with no rounded corners.
            for edge in [
                State::TiledLeft,
                State::TiledRight,
                State::TiledTop,
                State::TiledBottom,
            ] {
                state.states.set(edge);
            }
        });
        self.windows.push(AppWindow {
            id: self.next_id,
            room,
            window: Window::new_wayland_window(toplevel),
            slot,
            picture: None,
            changed: false,
        });
        self.next_id += 1;
    }

    fn toplevel_destroyed(&mut self, toplevel: ToplevelSurface) {
        let gone = |w: &AppWindow| is(&w.window, toplevel.wl_surface());
        if self.focused().is_some_and(gone) {
            self.release();
        }
        self.windows.retain(|w| !gone(w));
        self.stale = true;
    }

    // Menus come with the "several apps" step. Until then, dismissing them at
    // once is kinder than leaving an app waiting for one nobody can see.
    fn new_popup(&mut self, popup: PopupSurface, _: PositionerState) {
        popup.send_popup_done();
    }

    fn grab(&mut self, popup: PopupSurface, _: WlSeat, _: Serial) {
        popup.send_popup_done();
    }

    fn reposition_request(&mut self, _: PopupSurface, _: PositionerState, _: u32) {}
}

impl XdgDecorationHandler for App {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, Mode::ServerSide);
    }

    /// The world draws the frames, whatever the app would like.
    fn request_mode(&mut self, toplevel: ToplevelSurface, _: Mode) {
        toplevel.with_pending_state(|state| state.decoration_mode = Some(Mode::ServerSide));
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        self.request_mode(toplevel, Mode::ServerSide);
    }
}

impl SeatHandler for App {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<App> {
        &mut self.protocols.seat
    }

    /// The clipboard follows the keyboard.
    fn focus_changed(&mut self, seat: &Seat<App>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|s| self.display.get_client(s.id()).ok());
        set_data_device_focus(&self.display, seat, client.clone());
        set_primary_focus(&self.display, seat, client);
    }

    fn cursor_image(&mut self, _: &Seat<App>, _: CursorImageStatus) {}
}

impl DmabufHandler for App {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.protocols.dmabuf
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        match self.renderer.import_dmabuf(&dmabuf, None) {
            Ok(_) => {
                let _ = notifier.successful::<App>();
            }
            Err(error) => {
                tracing::warn!("an app sent a buffer the GPU will not take: {error}");
                notifier.failed();
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&self) -> &ShmState {
        &self.protocols.shm
    }
}

impl DataDeviceHandler for App {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.protocols.data_device
    }
}

impl PrimarySelectionHandler for App {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.protocols.primary_selection
    }
}

impl SelectionHandler for App {
    type SelectionUserData = ();
}

impl BufferHandler for App {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ClientDndGrabHandler for App {}
impl ServerDndGrabHandler for App {}
impl OutputHandler for App {}

delegate_compositor!(App);
delegate_xdg_shell!(App);
delegate_xdg_decoration!(App);
delegate_shm!(App);
delegate_dmabuf!(App);
delegate_seat!(App);
delegate_data_device!(App);
delegate_primary_selection!(App);
delegate_output!(App);
delegate_viewporter!(App);
