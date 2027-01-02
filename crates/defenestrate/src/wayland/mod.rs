//! What apps talk to: the Wayland protocols, as thin a layer over Smithay's
//! handling of them as will do.

pub mod selection;

use crate::{
    app::{App, Id},
    windows::AppWindow,
};
use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        renderer::{ImportDma, glow::GlowRenderer, utils::on_commit_buffer_handler},
    },
    delegate_compositor, delegate_data_device, delegate_dmabuf, delegate_fractional_scale,
    delegate_idle_inhibit, delegate_output, delegate_primary_selection, delegate_seat,
    delegate_shm, delegate_viewporter, delegate_xdg_activation, delegate_xdg_decoration,
    delegate_xdg_foreign, delegate_xdg_shell,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupPointerGrab, Window, find_popup_root_surface,
        get_popup_toplevel_coords,
    },
    input::{
        Seat, SeatHandler, SeatState,
        pointer::{CursorImageStatus, Focus},
    },
    reexports::{
        calloop::ping::Ping,
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
        wayland_server::{
            Client, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason, InvalidId},
            protocol::{
                wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface,
            },
        },
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface, with_states,
        },
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        fractional_scale::{
            FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
        },
        idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState},
        output::{OutputHandler, OutputManagerState},
        selection::{
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                set_data_device_focus,
            },
            ext_data_control::DataControlState,
            primary_selection::{
                PrimarySelectionHandler, PrimarySelectionState, set_primary_focus,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ShellClient, ToplevelSurface, XdgShellHandler,
            XdgShellState,
            decoration::{XdgDecorationHandler, XdgDecorationState},
        },
        shm::{ShmHandler, ShmState},
        viewporter::ViewporterState,
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xdg_foreign::{XdgForeignHandler, XdgForeignState},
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
    data_control: DataControlState,
    activation: XdgActivationState,
    foreign: XdgForeignState,
    // Held only to keep them on offer.
    _decoration: XdgDecorationState,
    _outputs: OutputManagerState,
    _viewporter: ViewporterState,
    _fractional_scale: FractionalScaleManagerState,
    _idle_inhibit: IdleInhibitManagerState,
}

impl Protocols {
    pub fn new(display: &DisplayHandle, renderer: &GlowRenderer) -> Protocols {
        let primary_selection = PrimarySelectionState::new::<App>(display);
        Protocols {
            compositor: CompositorState::new_v6::<App>(display),
            shell: XdgShellState::new::<App>(display),
            shm: ShmState::new::<App>(display, []),
            dmabuf: dmabuf(display, renderer),
            seat: SeatState::new(),
            data_device: DataDeviceState::new::<App>(display),
            // For `wl-copy` and the like, which have no window.
            data_control: DataControlState::new::<App, _>(
                display,
                Some(&primary_selection),
                |_| true,
            ),
            primary_selection,
            activation: XdgActivationState::new::<App>(display),
            foreign: XdgForeignState::new::<App>(display),
            _decoration: XdgDecorationState::new::<App>(display),
            _outputs: OutputManagerState::new_with_xdg_output::<App>(display),
            _viewporter: ViewporterState::new::<App>(display),
            _fractional_scale: FractionalScaleManagerState::new::<App>(display),
            _idle_inhibit: IdleInhibitManagerState::new::<App>(display),
        }
    }

    /// Something for an app to show, so that we know its window.
    pub fn token(&mut self) -> String {
        let (token, _) = self.activation.create_external_token(None);
        token.to_string()
    }

    pub fn forget(&mut self, token: &str) {
        self.activation.remove_token(&token.to_owned().into());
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
    /// Hears of it when the app goes.
    gone: Option<Ping>,
}

impl ClientState {
    pub fn new(gone: &Ping) -> ClientState {
        ClientState {
            gone: Some(gone.clone()),
            ..ClientState::default()
        }
    }
}

impl ClientData for ClientState {
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        if let Some(gone) = &self.gone {
            gone.ping();
        }
    }
}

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
        self.popups.commit(surface);
        if let Some(popup) = self.popups.find_popup(&root) {
            if let PopupKind::Xdg(popup) = &popup
                && !popup.is_initial_configure_sent()
                && let Err(error) = popup.send_configure()
            {
                tracing::warn!("a menu could not be placed: {error}");
            }
            // It is drawn along with the window it belongs to.
            match find_popup_root_surface(&popup) {
                Ok(window) => root = window,
                Err(_) => return,
            }
        }
        let Some(index) = self.windows.iter().position(|w| is(&w.window, &root)) else {
            return;
        };
        let window = &mut self.windows[index];
        let before = window.window.geometry().size;
        window.window.on_commit();
        window.changed = true;
        let resized = window.window.geometry().size != before;
        // One on a display in another room changes nothing where you are.
        let window = &self.windows[index];
        self.stale |= window.room == self.room.id || self.display_of(window).is_none();

        let window = self.windows[index].window.clone();
        if let Some(toplevel) = window.toplevel()
            && !toplevel.is_initial_configure_sent()
        {
            toplevel.send_configure();
        }
        self.announce_scale(&self.windows[index]);
        if self.windows[index].behind.is_some() {
            // By now it has said what it is called.
            self.recognise();
            let id = self.windows[index].id;
            self.wait_for_word(id);
        }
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
        let pid = owner.ok().and_then(|c| u32::try_from(c.pid).ok());
        toplevel.with_pending_state(|state| state.decoration_mode = Some(Mode::ServerSide));
        self.add_window(toplevel, pid);
    }

    fn toplevel_destroyed(&mut self, toplevel: ToplevelSurface) {
        self.close_window(&toplevel);
    }

    /// It still listens, whatever else it does.
    fn client_pong(&mut self, client: ShellClient) {
        let its = |w: &&AppWindow| w.toplevel().client() == client;
        let its: Vec<Id> = self.windows.iter().filter(its).map(|w| w.id).collect();
        for id in its {
            self.ponged(id);
        }
    }

    fn fullscreen_request(&mut self, toplevel: ToplevelSurface, _: Option<WlOutput>) {
        self.wish_fullscreen(&toplevel);
    }

    fn unfullscreen_request(&mut self, toplevel: ToplevelSurface) {
        self.unwish_fullscreen(&toplevel);
    }

    fn app_id_changed(&mut self, toplevel: ToplevelSurface) {
        self.named(toplevel.wl_surface());
    }

    fn parent_changed(&mut self, toplevel: ToplevelSurface) {
        self.adopt(&toplevel);
    }

    fn new_popup(&mut self, popup: PopupSurface, positioner: PositionerState) {
        self.arrange(&popup, positioner);
        if let Err(error) = self.popups.track_popup(popup.into()) {
            tracing::warn!("a menu with no window: {error}");
        }
    }

    fn popup_destroyed(&mut self, _: PopupSurface) {
        // Which window it was over is no longer known, so look at them all.
        for window in self.windows.iter_mut().filter(|w| !w.menus.is_empty()) {
            window.changed = true;
        }
        self.stale = true;
    }

    /// A menu wants every click and key until it closes.
    fn grab(&mut self, popup: PopupSurface, seat: WlSeat, serial: Serial) {
        let kind = PopupKind::from(popup.clone());
        let root = find_popup_root_surface(&kind).ok();
        let Some(root) = root.filter(|root| {
            // Only of the window you are using.
            let yours = |w: &AppWindow| w.toplevel().wl_surface() == root;
            !self.outside() && !self.slip_up() && self.focused().is_some_and(yours)
        }) else {
            popup.send_popup_done();
            return;
        };
        let Some(seat) = Seat::<App>::from_resource(&seat) else {
            return;
        };
        let Ok(grab) = self.popups.grab_popup(root, kind, &seat, serial) else {
            return;
        };
        let (keyboard, pointer) = (self.keyboard.clone(), self.pointer.clone());
        keyboard.set_focus(self, grab.current_grab(), serial);
        keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        self.menu = Some(grab);
    }

    fn reposition_request(&mut self, popup: PopupSurface, positioner: PositionerState, token: u32) {
        self.arrange(&popup, positioner);
        popup.send_repositioned(token);
    }
}

impl App {
    /// The app of this window has answered.
    pub fn is_there(&mut self, id: Id) {
        if let Some(window) = self.window_mut(id) {
            window.silent = false;
        }
        self.shutdown.hung.retain(|hung| *hung != id);
    }

    /// Put a menu where its app would like, but where you can see all of it.
    fn arrange(&self, popup: &PopupSurface, positioner: PositionerState) {
        let kind = PopupKind::from(popup.clone());
        let root = find_popup_root_surface(&kind).ok();
        let window = self
            .windows
            .iter()
            .find(|w| Some(w.toplevel().wl_surface()) == root.as_ref());
        let geometry = match window {
            Some(window) => {
                let mut space = self.menu_space(window);
                // The position is relative to the parent, which may be a menu.
                space.loc -= get_popup_toplevel_coords(&kind);
                positioner.get_unconstrained_geometry(space)
            }
            None => positioner.get_geometry(),
        };
        popup.with_pending_state(|state| {
            state.geometry = geometry;
            state.positioner = positioner;
        });
    }
}

impl XdgActivationHandler for App {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// Apps may not send you to a window. So only our own tokens count.
    fn token_created(&mut self, _: XdgActivationToken, _: XdgActivationTokenData) -> bool {
        false
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        _: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.answers(token.as_str(), &surface);
    }
}

/// So that a file picker, say, can be a dialog of another app's window. Who is whose
/// we hear as with any dialog (`parent_changed`).
impl XdgForeignHandler for App {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.protocols.foreign
    }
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
        self.see_whether_it_went();
    }

    /// We draw the mouse ourselves. But a video may do without.
    fn cursor_image(&mut self, _: &Seat<App>, image: CursorImageStatus) {
        self.fullscreen.no_mouse = image == CursorImageStatus::Hidden;
        self.stale |= self.filling().is_some();
    }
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

impl FractionalScaleHandler for App {
    /// Tell it at once, so that its first picture is right.
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        with_states(&surface, |states| {
            with_fractional_scale(states, |s| s.set_preferred_scale(self.scale.into()));
        });
    }
}

/// Video players ask for this while they play.
impl IdleInhibitHandler for App {
    fn inhibit(&mut self, surface: WlSurface) {
        self.doze.keep_awake(surface, true);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.doze.keep_awake(surface, false);
    }
}

impl BufferHandler for App {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ClientDndGrabHandler for App {}
impl ServerDndGrabHandler for App {}
impl OutputHandler for App {}

delegate_compositor!(App);
delegate_xdg_shell!(App);
delegate_xdg_activation!(App);
delegate_xdg_foreign!(App);
delegate_xdg_decoration!(App);
delegate_shm!(App);
delegate_dmabuf!(App);
delegate_seat!(App);
delegate_data_device!(App);
delegate_primary_selection!(App);
delegate_output!(App);
delegate_viewporter!(App);
delegate_fractional_scale!(App);
delegate_idle_inhibit!(App);
