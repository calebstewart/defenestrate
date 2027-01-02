# Architecture

How Defenestrate is built, and why. What it should look and feel like is in
[design.md](design.md).

## Contents

- [Choices](#choices)
- [Layout](#layout)
- [A frame](#a-frame)
- [The clock that tests stop](#the-clock-that-tests-stop)
- [Worlds to test in](#worlds-to-test-in)
- [Sharp text](#sharp-text)
- [Fullscreen](#fullscreen)
- [Day and night](#day-and-night)
- [The tablet](#the-tablet)
- [Displays](#displays)
- [X11](#x11)
- [The Rolodex](#the-rolodex)
- [The map](#the-map)
- [The clipboard](#the-clipboard)
- [The beeper](#the-beeper)
- [Sound](#sound)
- [The battery](#the-battery)
- [The volume](#the-volume)
- [The microphone](#the-microphone)
- [Photos and tapes](#photos-and-tapes)
- [Our own nested backend](#our-own-nested-backend)
- [A session of its own](#a-session-of-its-own)
- [Turning the computer off](#turning-the-computer-off)
- [Setting the time](#setting-the-time)
- [Signing a slip](#signing-a-slip)
- [The keyring's prompter](#the-keyrings-prompter)
- [The lock](#the-lock)
- [Rooms and the disk](#rooms-and-the-disk)
- [Changing files](#changing-files)
- [New windows](#new-windows)
- [The home room](#the-home-room)
- [The server room](#the-server-room)
- [Order of work](#order-of-work)

## Choices

| Choice | Why | Instead of |
| --- | --- | --- |
| Rust and Smithay | Smithay handles the Wayland protocols and leaves the drawing to us | wlroots, whose scene graph is 2D; Godot, which would also want to own the GPU, input and timing |
| Our own OpenGL ES 3 renderer | App windows arrive as GL textures in a context we can share | wgpu and Bevy, which would need GPU buffer sharing written by hand |
| Two crates | The world's rules can be tested without a display | One crate, where they would tangle with the drawing |
| A Nix flake | It builds, tests and runs the same everywhere | |

## Layout

`crates/world` turns directories into rooms and handles walking, hopping, aiming, focus,
travel between rooms, the lift and its board, the filing cabinet, the home room
and its furniture, the jump out of its window, the porch and its key, where a
portal fits, when it is night, where the lamps hang, workspaces and the rack with
their guns, what you hold and the bag it comes from, how the map lays out the rooms with windows and unfolds, where the clipboard's page and flags are and how a page turns, which kinds of systemd units there are and where their servers stand, where the camera and the camcorder stand and how you hold them, where the matches and the candle are and how the trash burns, the Rolodex and which applications are installed, the messages in the beeper and what its screen says, when a low battery is worth a warning,
what turning the Walkman does and what its lights show, where both are on your belt,
how coffee gets cold, where its mug stands and how you pour it,
how you get up to the clock on the wall and what its hands and its plug do there,
how you climb through the hatch, and what stands on the roof,
how the boom mic hangs in front of you and what its tag says,
where Pam holds out her clipboard and what your signature looks like,
carrying and throwing windows, where the trash can and the copier stand, and how
the can is shaken out or its papers lie on the floor. It knows nothing about Wayland or the GPU, and has no code
that changes files.

`crates/defenestrate` is the program:

- `app.rs`: the state, and one frame from start to finish
- `input.rs`: whether input walks or goes to the focused window
- `windows.rs`: where windows hang, their menus and dialogs, carrying, throwing
- `fullscreen.rs`: the window that fills the screen, and apps that ask for it
- `hands.rs`: switching what you hold, using it, and looking into the bag
- `luggage.rs`: the windows you have with you, new ones dropping into the bag, and
  prompts coming to your hands
- `prompts.rs`: the names of apps that show nothing but prompts
- `parcels.rs`: the files you have with you, the open folder, dropping one in the
  trash can, and the copier
- `trash.rs`: the can in your arms, on the floor or on fire, and the papers from it
- `matches.rs`: the matchbox, the match in your hand, and the candle
- `lens.rs`: the camera and the camcorder, what you see through them, and starting
  and stopping a tape
- `film.rs`: the thread that fills a tape, and `ffmpeg` at the end of it
- `keepsakes.rs`: the photos and tapes you have with you, saving them, and throwing
  them out
- `disk.rs`: moving, copying, trashing and saving. With `disk/trash.rs`, which reads the
  trash, restores from it and deletes for good, the only code that changes files
- `properties.rs`: what the open folder says about its file
- `tablet.rs`: the tablet and the terminal on it, and raising a window you hold
- `displays.rs`: the displays besides the main one, and what they show
- `desk.rs`: their monitors on the desk at home
- `x11.rs`: the X server for apps that need one, and whose windows are whose
- `launcher.rs`: the Rolodex, and the cards that become windows
- `clipboard.rs`: the clipboard, what becomes a page of it, and holding it up.
  `clipboard/history.rs` has the pages and what each of them pastes, and
  `clipboard/presses.rs` the buttons beneath a folder, a photo or a tape you hold up
- `map.rs`: the map, which rooms have windows, and going to one
- `beeper.rs`: the beeper, and finding the window a message came from
- `clock.rs`: what time it is in here
- `ticks.rs`: how long ago something was, and what is to happen in a moment
- `ladder.rs`: you up at the clock on the wall, turning its hands and pulling its plug
- `roof.rs`: the hatch to the roof, and the chair up there
- `antenna.rs`: turning the antenna up there, and what comes of pointing it at a network
- `tuner.rs`: what the world knows of the computer's Wi-Fi
- `timedate.rs`: what the world knows of the computer's time and network time
- `lamps.rs`: what light there is, and the cord on the lamp
- `battery.rs`: how full the computer's battery is, and warning you
- `walkman.rs`: the Walkman, and the keyboard's volume keys
- `buds.rs`: the ear buds, and what plays in the background
- `coffee.rs`: the thermos, and the mug that keeps you awake
- `kept.rs`: a yes or no that is kept for the next time, such as the ear buds and the lamps have
- `volume.rs`: asking the sound server how loud it is, and changing that
- `pulse.rs`: the connection to the sound server that this and the next have
- `microphone.rs`: who listens to your microphones, and muting them
- `boom.rs`: the boom mic that shows it, and the ways to mute from there
- `clerk.rs`: Pam, the slips that she has for you, and signing one
- `notify.rs`: the notification service that apps talk to
- `bus.rs`: the D-Bus session bus for apps in a nested run
- `sound.rs`: everything you hear, mixed into one stream. The recordings are in
  `assets/sounds`, and `SOURCES.md` there says where each comes from
- `gun.rs`: the portal guns, their portal, and the way out of a workspace
- `rack.rs`: the rack at home that the workspaces' guns hang on
- `home.rs`: the bed
- `servers.rs`: the server room, the units in it, and looking for one on its floor plan.
  `servers/front.rs` is what you do in front of a server, and `servers/console.rs` at the console of a rack
- `lock.rs`: the porch, where you are when locked out or logging out
- `doze.rs`: nodding off, being asleep, and the alarm clock
- `guard.rs`: what is typed at either lock, and who says whether it is the password
- `shutdown.rs`: the way out of the window, and the red button
- `power.rs`: what the world knows of the computer it may turn off or suspend
- `lift.rs`: stepping into a lift, using its board, riding
- `files.rs`: changing rooms, following changes on disk, opening files
- `wayland/`: what apps talk to. `selection.rs` in it reads what they copy, and hands out the
  clipboard's pages
- `backend/window.rs`: running nested, as a window on another desktop, or several
- `backend/tty/`: running as a session of its own, with the screen, keyboard and mouse.
  `logind.rs` in it turns the computer off and suspends it, `pam.rs` checks your
  password, `polkit.rs` has polkit ask you for it, `prompter.rs` has the keyring, gcr's SSH agent and
  GnuPG do so, `timedate.rs` sets the time, `network.rs` tunes the Wi-Fi, `units.rs` looks at
  systemd's units, switches them and reads their logs, and `userbus.rs` uses your D-Bus bus. Nothing else
  does any of that
- `log.rs`: the log file of a session, and its watchdog
- `cues.rs`: how the programs in a headless run say when they are done
- `backend/headless.rs`: running without a display, from a list of steps
- `render/`: the scene, the cozy look, window textures and lettering
- `stage.rs` and `stage/`: worlds to test in, only built for tests

## A frame

1. An app commits a new picture. Its window is marked as changed.
2. Smithay flattens each changed window, subsurfaces included, into one
   texture, which then gets mipmaps (`render/surface.rs`). This costs a copy.
   In return distant text does not shimmer, and the scene never sees the
   different kinds of buffer apps send.
3. `App::seen` says what there is to see and from where: a `Camera` and `Contents`. For
   another display that is a `Show`. Nothing else tells the renderer what to draw, but for the
   room, and that is left out if `Contents` say that you are outside.
4. The room and windows are drawn to an offscreen picture with depth and
   four-sample antialiasing (`render/mod.rs`).
5. The backend copies that to its window, to the screen, or to a PNG.
6. Apps are told they may draw again.

Nothing is drawn while nothing changes. The gun's portal always turns, so
pictures keep coming while one is in view.

Menus get textures of their own, since they reach outside their window. Each is
drawn slightly nearer the eye and smaller to match (`Place::nearer`), so it
clears the window's frame yet stays pixel for pixel, and the mouse can be
treated as moving on the window's own plane.

## The clock that tests stop

The world goes by `ticks.rs` rather than by `Instant`. Usually that is the computer's clock. A test, or
a headless run with `--clock steps`, stops it before there is a world. Then each step moves it on by
a sixtieth of a second, as fast as the computer can, and rings what has come due. Nothing is drawn
meanwhile. Threads of our own that the world waits for, such as the one that goes through the trash,
get to finish before the clock moves (`App::working`). If one takes longer than 20 seconds, the clock
goes by itself from then on.

Other programs cannot be told to hurry. So a headless run sets the clock going again, from what it
shows, once it starts one. With a bus or an X server it never stops.

With `--cues` the programs say when they are done (`cues.rs`), and the clock stands still for them.
Each gets the name of a socket. After every step the world asks there whether the program is done, and
serves it meanwhile. It deals with all it has received, makes a round trip to the compositor, and
says how much that was. Once nobody had anything to do, the clock moves. One that hangs says so, and
nobody waits for it. One that was killed or exits is waited for until it is gone. A program that
neither listens nor ends within a minute ends the run.

A tape is made by another program too, and that cannot wait. With `--tapes raw` there is none: the
world itself says what is on the tape by the clock that stands still, and the file has the pictures and
the samples as they are (`film.rs`). Each picture for the tape is drawn then. What `ffmpeg` makes of
the same is up to the tests in `film.rs`, without a world.

Whoever deals with other programs or with threads keeps to real time: sound, films, the sound server,
X11, D-Bus and what has the devices of a session in `backend/tty/`. What that decides about its
screens and terminals goes by `ticks` too. Clippy refuses `Instant::now` and calloop's timers
elsewhere (`clippy.toml`).

## Worlds to test in

Most of what used to take a run of the whole program is tested in `stage.rs`: the same world
with the same `start`, in the test's process, by a stopped clock. Each test runs in a process of its own with
a home of its own, as some of what it needs, like `HOME`, belongs to a whole process.

Apps are the little one from `tests/little_app`, in the same process too (`stage/troupe.rs`). When the
world would start a program, one of those opens instead. After every step the world and the apps
talk until nobody has anything left to say. So an app that draws whenever it may draws exactly one
picture for each of ours, and one that hangs is one that nobody lets talk.

Where it matters that an app is a process, the test has the world start it (`World::with_real_apps`).
It is the same little app, run by the test's own program, and answers as above.

These tests never draw. What the world looks like is a promise in two halves: a test on the stage checks what
is in `Contents`, and `render/tests.rs` that the renderer draws what is in there, and nothing else
of the room when you are outside.

## Sharp text

`world/src/monitor.rs` works out the one size windows have off a display of their own, from the size and
scale of the display. The nested backend asks the desktop which monitor its window
is on, and waits for that before any app starts. A headless run is told, with
`--display`. A session works it out from the size of the screen
(`likely_scale`), or takes `--scale`, also for one display (`--scale DP-1=2`). A window's scale on the wall follows from its spot
(`App::metres_per_pixel`), so nothing else may assume how many pixels go in a
metre.

Apps draw at the scale of the display, which need not be whole
(`wp_fractional_scale_v1`), or if the window would not fit the picture then, at
the largest eighth below that at which it does. Sizes are multiples of eight, so
either makes for whole pixels. Snapping puts the camera where one pixel the app
drew covers one screen pixel (`Camera::snapped`). Tests ending in
`pixel_for_pixel` measure it in finished pictures. Below a scale of 1 the picture
does shrink, and so does that of an app that only knows whole scales.

Both follow a change only once it has lasted a moment (`App::settle`), since every
app has to draw anew for it.

## Fullscreen

A window that fills the screen stays in its spot on the wall. Only the camera moves, to where
the window's picture covers the view (`Camera::filled`). So the mouse, menus and dialogs
work as ever, and as on the desk you always face the window and never a dialog of it
(`App::faced`).

`App::filling` is that window. It is one only while it or its dialog has the
keyboard, so whatever takes that away ends it, and nobody has to remember to.
`App::watch_filling` notices before the next picture. Locking does not take it away.

`App::fit_windows` tells the app, as it does about any size or scale. Nothing jumps
meanwhile, as a picture of any size fits the window's spot, and the camera follows
when the new one is there.
From then on `App::nothing_else` holds and the room is not drawn. What is to show over the
window has to be in `App::filling_contents`, or in `App::write_on` with the captions.

`AppWindow::wishes` is for an app that asked and does not have the screen: until you
click its window, or for as long as that is on a display.

## Day and night

`App::light` says how far night has fallen (`world/src/night.rs`, from the minute that
the clock shows) and whether the lamps are warm. `render/light.rs` makes colours of that.

Every shader multiplies what it draws by the uniform `lamps`, which `Scene::shine` sets.
By day and in white light that is 1. The room's own shapes get a little less than windows
and lettering do.

Lamplight does not fall on what is outdoors, nor on the bulbs. Those are shapes of their
own (`cozy::Shapes`), drawn first and without it, and are made in night's colours
instead. A room is made again when its light changes (`Scene::relight`), so once a minute
at dusk and at dawn. So are the lawns that the displays keep.

`Contents::light` is day unless you set it, which is why the porch never changes. The veil
is never tinted, as it carries over from the porch to the room.

## The tablet

The tablet's window hangs in no room. While you type on it, the program treats it
as standing at the origin with an eye of its own in front (`App::eye`), so that
the mouse, menus and dialogs work as on a wall. `world/src/hands.rs` then moves
what that eye sees to where you are and shrinks it, so that it looks the same but
is too near to poke through a wall. The bag is drawn small and near
for the same reason. `the_tablet_is_pixel_for_pixel` measures the result.

A window you raise in your hands works the same (`Spot::Carried`, `App::raised`). Its dialogs
are also there while it is lowered: `hands::held` in the world crate says where. You can only
type in one that your hands hold, so whatever takes it out of them also ends that
(`App::work_tablet`).

The terminal that opens on it is the one whose process descends from the command
we ran. Some terminals have one process for all their windows. For those it is
the first new window, within five seconds, of a process older than the command.

`Subject::Raised` stands for the raised tablet while it has no window. Something
else to raise that takes the keyboard or the mouse needs a `Subject` of its own, as the
Rolodex has. Cameras and photos do without. Another thing to
hold is one more `Item`, with a size in `world/src/bag.rs` and a drawing.

## Displays

`displays.rs` keeps the displays besides the main one. A backend plugs them in
(`App::plug`), says what size and scale they have (`App::display_is`), and takes
their pictures. `DisplayId` stays the same for as long as one is plugged in. The
number you see does not.

`Spot::Display` is a spot like those on the walls, with its place from
`world/src/home.rs` (`screens`), so sitting down is the usual snapping. There are
some differences:

- Its window has a size and a scale of its own. Ask `App::usual` and
  `App::scale_of` rather than the main monitor. `App::fit_windows` tells an app
  whenever these are not what it was told last, wherever its window went.
- You sit close to it. A dialog stands out only a little, and is made smaller to
  match, as on the tablet (`App::faced`, `App::face`). The camera always faces the
  monitor, never a dialog.
- It is pictured and may draw while you are in another room, at the pace of its
  display (`App::paced`). Its commits do not redraw the main view from there.

What a display shows is not a view of the room but a flat picture
(`render/display.rs`): the lawn, the window over it and the mouse. `Show` holds
all there is to it. One that equals the last is not drawn again. The lawn never
moves, so each display keeps one picture of it, which its monitor on the desk
shows too (`world/src/outlook.rs` says which way it looks).

While `App::outside` holds, a `Show` is dark and has nothing else in it, so it
cannot tell what is on the display. Anything else to put on one must go through
`App::show` too.

Nested, every display is a window with an EGL surface of its own, and all share
one context. Each is drawn when the desktop asks for it, so a hidden one holds
nothing up.

## X11

`xwayland-satellite` runs Xwayland and shows us every X11 window as an ordinary
Wayland one, so nothing else has to know about X11. Smithay's own X window manager
would have been much more work.

- **It starts with the first app that needs it.** `X11::open` takes a free display and
  listens on its sockets, and `App::launch_in` gives that `DISPLAY` to apps. The
  desktop's own never reaches them. When somebody connects, the satellite gets the
  sockets (`-listenfd`) and answers them.
- **If it ends,** its windows close, and it starts again for the next app. After three
  times in a minute there is no more X11. Without the program there is none at all,
  and a warning says so.
- **Its log** is the system's, if there is one.

**Whose window is it?** For Wayland they are all the satellite's. But Xwayland knows
which process each one came from, and tells us on a connection of our own (the
X-Resource extension). The satellite does not say which X11 window goes with which of
ours, so we match them by class and title, the oldest first (`Guests`). It makes the
app ID and the title of those.

That takes a moment, so such a window starts out without a process (`Behind`), and has
to wait for that before you hear of it, for 250 ms at most. Then it
goes where any other would (`App::place_for`). If we never find out, the
app ID or the activation token can still lead to its card. Otherwise it drops into the bag.
What the X server said of a window that never came is forgotten after a second, or a
later one could be taken for it.

Xwayland may be waiting for us while we want something from it. So only threads of our
own talk to it, and never the event loop.

**Is the app there?** The satellite answers our pings whatever its apps do. So we
ask them over X11 (`_NET_WM_PING`), a little after the request to close, which takes
the longer way. An app that does not say it would answer counts as being there. The
satellite has to answer as well, or the app never heard that it should close.

**Scale.** The satellite turns a size into pixels with the scale it knew when the size
came. So the scale always goes first, and after a new one the size goes again
(`App::fit_windows`).

**Tests.** All this only needs a `Host`, which has little to do with a world. On the stage the little
apps' windows pass for the satellite's, and the test says what the X server would
(`stage/x11.rs`). That the real ones do what we rely on is up to `x11/satellite.rs`: it runs
`xwayland-satellite` and an app that needs X11 on a Wayland server of its own, as small as will do.

## The Rolodex

`world/src/apps.rs` reads the desktop entries in `$XDG_DATA_HOME` and
`$XDG_DATA_DIRS` each time the Rolodex opens. It leaves out hidden ones and those
for one particular desktop. Icons come from the hicolor and Adwaita themes and
from `pixmaps`, whatever theme you use elsewhere. `resvg` reads and scales them,
and paints the cards (`render/rolodex.rs`). An app without an icon gets its first
letter.

A card you pulled out counts as a window from then on (`launcher.rs`): it can be
carried, takes up a spot and goes from room to room. Its app's window takes its
place. We find that window by, in this order:

1. its process: it descends from the one we started, or it has a window already
   that calls itself what the card says
2. the activation token we gave the app, if it shows that (xdg-activation)
3. its app id, if that is the entry's `StartupWMClass`, its name on disk or its
   program

The last two only come after the window has opened, so it may be in the bag for
a moment, or be taken for the tablet's terminal. Otherwise activation
only answers what you just asked for, with the beeper, T or the cabinet. No app can take
the keyboard with it unasked.

Each app from a card gets a process group of its own, so that Q stops all of it.

## The map

`world/src/map.rs` has no idea where windows are. It gets the rooms to show, each with a
plan (`Plan`): its floor from above, and where windows hang there. A room you are not in is
planned as any room with a lift would be, which has every spot for a window, so it takes no
look at the disk. `lay_out` puts them in a tree of their directories. A directory with no
windows, where paths do not part, is only a name on the way to the next. Workspaces come
last, in a row of their own. It all shrinks to fit one sheet, and the names stop shrinking
at a size that can still be read. The same file unfolds the sheet (`Pose`): a booklet in
your hand that opens across the middle, and then an accordion of four panels. It says
which side of each piece you see, and which point of the sheet you look at.

`map.rs` asks the windows where they are each time it draws, so that it is never out of
date and keeps nothing. Each panel is a picture of its own (`render/map.rs`), painted
again only when something on the sheet changes. The outline and the tag are drawn over
it, and the tag's pictures are the windows' own.

Going there is what the portal gun's portal would do: `world/src/gun.rs` finds a spot for
the portal near the entrance (`arrival`), with the windows of that room in the way, and
the gate is the home gun's, as if you had fired there. Home needs none.

## The beeper

`world/src/beeper.rs` has all its rules: what is kept, how long it stays up, how
text is wrapped and what the buttons do. It knows no D-Bus.

Its display and everything else in the world that tells the time ask `App::clock`.
The event loops wake twice a second, and `App::wants_redraw` asks for a new picture
once the minute is another than the last one shows, also after a suspend. In a headless run the clock stands still, at 10:10 unless
`--time` or the step `time` says otherwise. What ends up on disk, such as the names
of photos and when a file was trashed, has the computer's own time.

`bus.rs` runs a `dbus-daemon` for the apps in a nested run, with its configuration in
memory and its socket in `$XDG_RUNTIME_DIR`. `App::launch_in` gives apps its
address. It ends with the program, however that ends. It starts no services on
demand, since a second keyring or portal would fight with the desktop's over the
same files. Without `dbus-daemon`, apps keep the bus they had and a warning says
so. In a session or a headless run they get none. A session uses [the user's bus](#the-users-bus) instead.

`notify.rs` answers on either with `zbus`, on threads of its own, one call at a time.
What comes in reaches the program over a channel, like any other event. Signals
only go to the app that sent the message.

The window a message came from is found by, in this order:

1. the process that sent it, or the nearest above it that has a window: a
   terminal, for `notify-send`. We look these up before we answer, as that ends
   right after.
2. a process that the sender started
3. the app id, if that is the `desktop-entry` in the message

If there are several, the app gets a second to say which, by showing the
activation token that came with the action. After that it is the one you used
last. This is the only way activation moves you, and only because you just asked.

Its body and screen are drawn small and near, like the tablet, with each dot a
whole number of pixels (`Sight`). `render/dots.rs` has the letters.

A headless run gives apps no bus and makes no sound. The `notify` step stands in
for an app. With `--bus own` it gets a real bus, and its clock goes by itself. It refuses `--bus user`.

Tests start no `dbus-daemon`. `bus/fake.rs` is a bus in the test's process, made by the specification
and with `zbus` to read and write messages. It knows names and who waits for them, match rules, calls,
replies and files, and it starts no services. It is as good as its one test: that has the same
conversation with it and with the real bus, which also shows that the configuration we give
the latter does what we need. On the stage `World::plug_in` puts the beeper on such a bus, and
`World::hear` has threads and the bus say what they have to say while the clock stands still.

## Sound

Whatever makes a noise says so with one call, `sounds.play(Noise::Hop)`, or
`hear(noise, at)` if it is somewhere in the room. That puts a note in a queue of
256 and never waits: if the queue is full, nobody hears that one.

A thread of our own takes the notes. It decodes the recordings once, at the
start, and hands what plays to the mixer: up to 24 sounds at once, a soft start
and end for the lift's motor, which loops, and a limiter. Recordings of the same
noise take turns. The sound server asks the mixer for the next piece from a
thread of the `pulseaudio` crate, 40 ms ahead.

The server may be slow, or not there. So the thread that takes the notes never
waits for it either: another one connects. If there is no answer within three
seconds, or the server stops asking for more, what was to play is dropped, one
warning is logged, and the next noise after ten seconds tries again. After two
silent seconds the stream is paused, and nothing wakes up until the next noise.

What flies out of a window calls `sounds.throw(distance)`. That plays `throw`, or `hit` if it
lands on somebody, which `Yells` decides. Each recording of `hit` is all of it: the whoosh, the
silence while it falls, the thud and the yell. So nothing has to wait for the right moment, and
the hush as you lock also stops a yell that is still to come. `Yells` chooses the recording
too, and the note carries it, so that a tape has the same one. A headless run hits nobody
without `--yells`, and with it always goes the same way.

Pam speaks with `sounds.say(Noise::Pam)`, which chooses the recording in the same way and for the same
reason. Those that follow the pen or the stamp begin with 0.3 s of silence, so the two are played at
once.

**The background** is seven recordings that loop (`LOOPS`). They are not equally long, so they
meet differently each time. `App::listen` says after every turn of the event loop which of
them there should be, if any, and `Sounds::surround` passes on what changed.

- They take a moment to read. A thread of its own does so once those for a place are first
  wanted, and never if your ear buds are in. They stay in memory as whole numbers, 21 MB in all.
- It goes by the room alone, and not by what has your attention: the fans of the server room go on
  at its floor plan too.
- What there should be is kept in the mixer, not in the queue. So it goes on once a server that
  went away is back, which is at the next noise.
- With a background the stream never pauses. That takes about 1% of a core, and our threads wake
  up some 200 times a second between them. Without one the stream rests after two seconds as
  before, and nothing wakes up. `a_background_costs_little_and_none_nothing`
  measures both, if you ask for it, with a server of your own in `PULSE_SERVER`.
- A new tape is told what there is, and starts it from the beginning.

**The antenna's radio** is two more loops (`RADIO`), a hiss and a tone. `App::listen_to_sky` says
in the same place how clearly it is to play, if at all, which `Sky::clearness` knows. `Sounds::tune`
passes that on in fiftieths, so that turning the antenna does not fill the queue, and the mixer glides
there, so that nothing clicks. Like the background it is kept in the mixer, and read once it is first
wanted: 2 MB more.

`crates/world` has no sounds in it. `Arms::walk` says when a foot lands, and
`Ride::runs` whether the car moves.

`--sound-log FILE` writes down what a headless run would have played, which the
tests read. Each line has the seconds since the start, the name and how loud it
is. The motor, the `radio` and each part of the background have a second line, at 0, when
they stop, and `hush` is where you go out on the porch:

    0.412 step         1.00
    1.204 door-open    1.00
    1.790 door-shut    1.00

## The battery

`world/src/battery.rs` has the bars and when to warn. `battery.rs` reads
`/sys/class/power_supply` every five seconds, on a thread of its own since some firmware is
slow, and sends a note only when something changed. So there is no new picture otherwise.

- A battery that does not say how full it is, or is gone, is only believed the third time in
  a row. Some do that for a moment, just after waking for one.
- Several are weighed by what they hold. Those with the scope `Device` belong to mice and
  such.
- What counts is whether it runs down (`Discharging`). Only if it says nothing useful does it
  matter whether a charger is `online`.
- Warnings are messages like those of the apps, but come over no bus.

A headless run never looks at the real one. It has none, or a pretend one with `--battery 72`
and the step `battery`. The tests of `battery.rs` read directories of their own.

## The volume

`world/src/walkman.rs` has the steps, what the lights show and how long it peeks up.
`volume.rs` asks the sound server. The `Client` of the `pulseaudio` crate can neither set
a volume nor say when one changes, so this is a second connection, which uses the protocol
layer of the crate directly. PipeWire speaks it too, with its PulseAudio server.

- **Nothing waits.** A key leaves a note in a queue of 32 for a thread of its own. That one
  waits for the server, for three seconds at most, and sends back what it says over a
  channel. Notes older than a second are dropped, so the volume does not jump once a slow
  server is back. A connection that broke is tried once more at once, and after that at
  every press, and every second while you hold the Walkman up. A press that is tried again
  goes for the same level, so that it counts once.
- **It shows what the server says.** We subscribe to outputs and to the server itself, which
  has the name of the default one, and look again at every change.
- **It starts at the first key or lift,** not before.
- The left and right keep their balance, also through 0%, as we remember that for each
  output.
- Without a cookie file we send 256 zeros. PipeWire wants no particular ones, but refuses
  any other length.

`App::input` takes the volume keys out before anything else sees a key, and repeats them
with a timer, since neither backend repeats keys.

A headless run has no volume, or one in memory with `--volume 40`. `volume/tests.rs` has a
small sound server in a temporary directory. `agrees_with_a_real_server` there runs only if
you ask for it, against the socket in `DEFENESTRATE_TEST_SERVER`: start a server of your
own with an output that goes nowhere.

## The microphone

`microphone.rs` has a third connection to the sound server, with a thread and an event loop
of its own, from the start of the program. It subscribes to sources, to what records from
them, and to the server. At every change it looks at all of them again and sends a `Hearing`:
who listens, and whether none of them hears anything. A server that is not there it seeks
every five seconds.

**The light must never lie.** `Hearing::muted` is what the last look found, for every source
that somebody listens to. PipeWire confirms a request to mute before it has muted
anything, so an answer counts for nothing. If a source is still open after a second and a half,
words say that it could not be muted.

- **What counts as listening:** a stream that is not paused and that is connected to a source
  which is no monitor of an output. Meters take a few samples in a second, so
  fewer than 1000 do not count. PipeWire marks both ends of a filter with the same
  `node.link-group`. Such a stream is no app, and its source is silent once all that it is made
  of is. Anybody can claim that mark, so both ends must have the same `client.id` as well, which
  the server gives out.
- **Sources are read by our own code,** not the crate's: that refuses states it does not know,
  and one broken source would hide all the others.
- **Orders are `Mute` or `Open`,** never "the other one", as what you saw may have changed.
  Muting holds on to that: a source that comes later is muted too. If somebody else opens
  one, it lets go rather than fight. Opening turns on those that it muted and those that
  somebody listens to, or the default one if there are neither. One that was unplugged
  meanwhile is turned on once it is back.
- **Names** come from the process. `App::name_listener` goes from that up through its
  parents, as long as they are the same program, to one with a window, and from that to the
  desktop entry. Programs that talk to PipeWire itself have their process only with their
  client, which is asked for then. A number out of a sandbox means another process out here,
  so the name of the program has to fit.
- Programs that use ALSA without PipeWire, or JACK, are not there to be seen. Nor is a
  second source that somebody linked to a stream by hand.

`world/src/boom.rs` has the rest. `Lag` is where it hangs while you look around, `Visit`
when it comes and goes, and `Shift` takes it from one spot to another. Only angles lag, so
walking moves nothing. `Scene::draw_boom` draws it after everything else, in front of it all with
the depth cleared, and without its names. Then the camcorder gets its picture, and only then
`Scene::write_tag` puts them on.

A headless run has no microphone, or one in memory with `--mic`.
`microphone/tests.rs` has a small sound server like that of the volume, one that confirms
first and mutes later too. `agrees_with_a_real_server` there is for a server of your own with a
source that goes nowhere and something that records from it.

## The clipboard

`clipboard/history.rs` knows nothing of Wayland: a `Copied` is text, a picture, files, a photo or a
tape, and says which types it can be pasted as (`offers`) and what those are (`give`).
`wayland/selection.rs` is between that and the apps.

**An app's own copy stays its own** for as long as the app has it, and we only read along. Smithay
passes the pipe from app to app, as it would without us. Our page stands in when the app's
source is gone, or when you put another page on top. So a spreadsheet does not hear that its cells
are no longer on the clipboard.

- **Reading.** Smithay tells us of a copy just before it keeps the source, so we ask for it from an
  idle callback. We read text, HTML, one picture (a PNG rather than another) and lists of files.
  Each goes over a pipe that a thread of its own waits at, for 10 s without a byte at most. The next
  copy drops it. The event loop never waits for an app, and headless runs with a clock that
  stands still do not either.
- **Is the source gone?** Nobody tells us. Smithay drops a dead one only as it sends the selection to
  another client, so we have it send that to a client of our own, who is nobody, and then ask for a type
  that does not exist. We do so when a client leaves. An X11 app's source is the satellite's, which
  outlives it: once the last window of the process that copied is closed and
  that process has ended, our page takes over.
- **Secrets.** An offer with `x-kde-passwordManagerHint` is not read, whatever its value. It gets
  through `xwayland-satellite` as well.
- **Handing out.** A thread writes to the app that pastes, with the same patience. While you are locked
  out or asleep nothing of ours is written. An app's own copy goes past us. Files are offered as `text/uri-list`, as what file managers
  have for copied files (always `copy`), and as their paths.
- **`ext-data-control-v1`** is there, so that `wl-copy` and `wl-paste` need no window. Any
  program that runs here can read what is copied with it, also while the screen is locked.
- **The primary selection** is Smithay's alone.

A file's page remembers the file as `disk.rs` does, by device, inode and time of birth. Threads look
again when you hold the clipboard up and when somebody pastes, as a disk may not answer. A cabinet tells it where a moved file went.

A tape is a file without a name, which no other program can open later. So its page gives it one:
`linkat` from `/proc/self/fd`, in a directory of this run in the cache directory. It goes with the page. If
we crash it stays, and the next start removes the directories whose lock nobody holds.

Pictures are read on a thread too, and a page has a small one (`Scan`). Nothing is decoded that
claims to have more than 40 million pixels.

Pam's clipboard (`clerk.rs`, `Board`, `Page`, `Slip`) has nothing to do with this one, and what
is typed there never comes near it.

## Photos and tapes

`App::draw` is the only one that hands pictures to either, in the part that draws
the room. The porch is drawn before that, and returns. `App::go_out` stops the tape
before it changes anything else.

A photo is one more picture of the same moment without anything in front of it,
read back at once. It is kept at full size in memory, and made into a PNG on a
thread of its own. What you see of it is a smaller texture (`Scene::keep`).

A tape must not hold up the world:

1. After the scene is drawn, and before the words and the crosshair, the picture is
   copied to one as large as the video, with the lettering on it, and sent to one
   of three buffers (`render/reel.rs`). If none is free, the tape does without.
   A video keeps the size it started with. Later ones get black bars.
2. A timer fetches those that have arrived, and offers them to the thread in
   `film.rs`, which has a short queue. If that is full, again it does without.
3. The thread runs 150 ms behind, by a clock of 30 pictures a second. For each it
   takes the newest that is old enough, or the last one again. Where nothing moves
   nothing is drawn, so that is most of them. A blink of the red dot asks for a new
   picture twice a second.
4. `ffmpeg` gets the pictures on one pipe and the sounds on another, each with a
   thread that writes, as it reads them in no particular order. It writes H.264 and
   AAC to the tape in pieces that can be played up to wherever it ends.

The tape has the notes for the mixer too, with their times, and a mixer of its own
that plays them by the clock of the video (`Soundtrack`). So it also has them
without a sound server.

It is a file without a name in `$XDG_CACHE_HOME/defenestrate`. If we stop, however
suddenly, it is gone. To play one that is not saved, the opener gets a link to it
under `/proc`, in `$XDG_RUNTIME_DIR`. On [the clipboard](#the-clipboard) it has a name, for as long
as its page is there.

## Our own nested backend

Smithay's winit backend drops relative mouse motion, which looking around
needs. `backend/window.rs` replaces it. It could go once a Smithay release
includes [pull request 2354](https://github.com/Smithay/smithay/pull/2354).

## A session of its own

`defenestrate --session`, on a virtual terminal you logged in on, has no desktop
around it (`backend/tty/`). libseat hands us the graphics card and the input devices,
and logind asks polkit whether we may switch terminals. Only one graphics card is used.

- **The picture** is copied, upside down, into a buffer that the screen reads. The next
  is drawn once that one is on the screen, so the screen sets the pace. If the
  screen never answers we go on after a second. If the one you look through refuses
  pictures for five seconds we quit. Another one is asked again every second.
- **Displays.** `Card::arrange` looks which there are, when the kernel says that
  something was plugged, when the lid moves, and after a suspend or another terminal.
  Each has its own `Screen`, at its own pace. You look through the one from
  `--main-display`, or else the one you began with, which is the laptop's own if it
  has one. If that goes you look through another until it is back. With none left the
  world waits. A shut laptop's own display counts as gone while there is another.
- **Input** comes from libinput, with the pointer acceleration that desktops use.
  Touchpads take taps. While you walk they do not rest when a key is down, or you
  could not look around with W held. While something has the keyboard they do.
- **Order.** Sources in the event loop only note what happened (`Happening`), and
  `Round::turn` acts on it, in order. Devices are let go before the session is.
- **Another terminal.** Input and drawing stop until you are back, and every key counts
  as released. Then the screen is set up from scratch, whatever state it is in.

Nobody may get stuck in here:

- Ctrl+Alt+Backspace quits at once and Ctrl+Alt+F1 to F12 switch terminals. They are
  taken out before the world sees any key (`Keys`). While you are
  [locked out](#the-lock) the first does nothing, or it would open the lock.
- They need the event loop. If that stands still for 20 seconds, the watchdog aborts,
  and logind gives the screen and the keyboard back. Anything that blocks the main
  thread for that long, such as a disk that hangs, ends the session.
- `--quit-after 60s` ends it by itself, for a first try. If a real lock holds then, it
  waits until you are back in.
- Each run writes `$XDG_STATE_HOME/defenestrate/session.log`, and nine older ones are
  kept. It begins before anything that can fail, even a mistake in the arguments, as a
  login screen shows no errors. Only a mistaken `--session` inside a desktop leaves the
  log of a session that is still running alone. That one holds a lock on it. Standard error goes there, so it has panics and what the libraries and apps
  say. It must never have what you type: Smithay's traces of the keyboard stay off, whatever
  `RUST_LOG` says (`tells_no_keys`).

### The user's bus

Apps in a session use the user's bus, so that it starts portals and the keyring for them
(`backend/tty/userbus.rs`). Only a session can have a `Claim` to it: like `Logind`, that
takes a `LibSeatSession`. Before the first app starts we

1. look whether another desktop of the user is running. Either logind has another
   graphical session of theirs on a seat, or the display that systemd knows of answers.
   Then we leave the bus alone and start one of our own, as in a nested run.
2. stop `graphical-session.target` if it is still active. Nobody answered, so it is from a
   desktop that crashed, and its services could start again on our display.
3. wait in line for `org.freedesktop.Notifications`. Mostly nobody else has it. If someone
   does we stop nobody, and get it when they leave. Nobody can take it from us.
4. tell systemd and the bus our `WAYLAND_DISPLAY`, `XDG_CURRENT_DESKTOP` and
   `XDG_SESSION_TYPE`, for the services that they start. Those do not get our
   [X11](#x11) display.
5. start the portal.

**The portal** is a child of ours. Its systemd unit has
`Requisite=graphical-session.target`, and many things start with that target: the bars,
lock screens and notification daemons of other desktops, and whatever else people hang on
it. So we never start the target. We run the command from the portal's D-Bus service file,
and as its name is then taken, the bus does not try the unit. That also avoids drop-ins for
the unit that are meant for another desktop. What the portal needs in turn, such as the GTK
file picker, the bus starts without the target. Nor could the bus start the portal again, so
we do if it crashes, three times.

**The broom** cleans up. It is the program itself, run with `--sweep-up`, and waits on a
pipe that closes when we are gone, also after a crash or `kill -9`. Then it takes back what
we told systemd and the bus, unless the display or the desktop there is no longer ours. When we
quit we wait for it, two seconds at most. A bus cannot forget a variable, only make it
empty. dbus-broker passes that on to systemd in its own time, so the broom waits for that
before it removes them there.

If another desktop starts while we run, it tells systemd about its own display, and we do
not fight over that.

### Testing a session

What a session decides is apart from its devices, so that tests can play those:

- `round.rs` has what happens each time it goes round, and `screen.rs` what is on which screen. They
  know the devices only by what they ask of them: `Seat`, and `Gpu` with a `Surface` for each display.
- `Host` has the real ones: the terminal and its input devices (`Console`), and the card (`drm.rs`).
  Only `Host` gives out a `Logind`, `Timedate`, `Claim`, `Pam` or `Polkit`, for which it needs its
  `LibSeatSession`. A `Round` has none of them, so one that pretends is no way around that.

`stage/session.rs` has a world with a `Round`, and a card that keeps what the world had drawn for each
picture it was handed. The clock only moves when the test says so. To see that nothing of the room gets
out while it is locked, the same happens in an empty home and in one that is lived in, and each picture
has to be the same.

What a session leaves behind is tested with ordinary processes. One of them has a `Claim` to a bus of the
test's own and a watchdog with short seconds. It quits, is killed or hangs (`userbus.rs`).

No test opens the real devices, translates what libinput says, or sees whether logind, polkit, the card and
we get along. `CLAUDE.md` says what a person should try after a change to that.

### From a login screen

`nix/module.nix` is `programs.defenestrate` for NixOS. It adds an entry to
`services.displayManager.sessionPackages`, where login managers look.

- **The entry** runs a script with `defenestrate --session`, the agent and `extraArgs`. It drops
  the `WAYLAND_DISPLAY` that an earlier desktop may have left behind, which we would
  refuse to start with, and passes on the keyboard of `services.xserver.xkb`. It ends in
  `exec`, so whoever quits gets the login screen, not a shell. `--login-screen` tells the
  program so. Without it [the lock](#the-lock) says that a crash leaves a terminal open.
- **The seat.** A login manager may still be switching to our terminal when we start, so
  we wait for it for five seconds.
- **It comes last** in the list. Without a default session, NixOS starts the first one in
  it for an automatic login.
- **Portals.** It turns on `xdg.portal` with the GTK ones, which have a file picker, and
  picks them for the desktop `defenestrate` only.
- **The keyring** is up to the system. With `services.gnome.gnome-keyring.enable`, NixOS
  has the login unlock it with your password. After an automatic login it is locked, as
  nobody typed one.
- **`graphical-session.target`** is not started (see [the user's bus](#the-users-bus)). NixOS
  starts it for sessions it does not know, with SDDM, LightDM and ly.
  `X-NIXOS-SYSTEMD-AWARE` in the entry's `DesktopNames` prevents that.

`nix/module-test.nix` is among the checks: it looks at the configuration, and runs the script of the
entry. Nothing logs in with a real login manager.

## Turning the computer off

The world has a `Power` (`power.rs`), which pretends unless somebody gives it a
`Machine`. There are two of those. `Logind` (`backend/tty/logind.rs`) means it. To make
one you need a `LibSeatSession`, the seat of a real terminal, which a nested or headless
run does not have. The other writes down what it is told, for `--power-log`. So no check
keeps a test from turning your computer off; there is nothing for it to call.

`Logind` talks to logind on the system bus, on threads of its own. The world only sends
orders, and what comes of them arrives over a channel as `News`. If there is no answer the
world gives up by itself, so it neither waits nor stays dark. zbus does a connection's
work on the thread that is in `block_on`, so that thread must not wait for orders in there.

- **Leave.** We ask `CanPowerOff` or `CanSuspend` first, and name the program that is in
  the way. polkit never asks for a password there, and we override nobody, even if logind would let us. Others who are logged
  in do not stop logind where polkit lets whoever sits at the screen do this, as on NixOS,
  so we say that they are there.
- **Closing the apps** is shared with logging out (`ask_to_close` in `lock.rs`). Each is
  also asked whether it is there (`xdg_wm_base.ping`), which tells one that has hung from
  one that has a question.
- **Before a suspend** logind waits for us, five seconds at most, since we hold a delay
  lock. `App::before_sleep` is called for every suspend, whoever wants it. It puts you to
  sleep, which locks. Each picture goes to its screen with whether it is `plain`, that is
  shows nothing of the inside, and `App::gone_dark` drops the delay lock once all that
  are on the screens are. A screen that has none after four seconds is switched off.
- **After it** `App::after_sleep` lights the clock. That logind agreed does not mean that
  the computer slept. `Logind` compares two clocks for that. If it did not, the graphics
  card may still have been reset, so the screens are set up from scratch. The sound
  server may have gone meanwhile, so the next noise asks for a new stream.

## Setting the time

The world has a `Ladder` (`ladder.rs`) with room for a `Keeper` (`timedate.rs`). Like a
`Machine` there are two. `Timedate` (`backend/tty/timedate.rs`) needs a `LibSeatSession`, and
asks systemd's timedated on the system bus. The other writes down what it is told, for
`--time-log`. Without one every wish fails at once.

- **polkit may ask for a password.** This is the only thing here that lets it, so the call
  takes as long as you do. It has a thread and a connection of its own without a time limit,
  and the other thread still says how things are meanwhile. What comes of a wish is `News`.
- **The time moves by so much**, and is not set to a moment. timedated adds that up once it
  is allowed to, so that typing a password does not make the clock late.
- **The plug believes `NTP`, not the reply**, and looks for it for five seconds at most.
  timedated only announces what it did itself, so there is a look in every room you come into,
  and every two seconds while you are up there.
- **On NixOS** systemd may not change which services start with the computer. There
  `SetNTP(false)` fails, and the service runs on. So if `/etc/systemd/system` is read-only we
  ask systemd to stop that service (`StopUnit`), for which polkit may ask too. It is back
  after a restart of the computer, or once you plug it in again.
- **Somebody has to ask** you for the password. That is [Pam](#signing-a-slip), or the program in
  `--agent`.
- **Nothing else goes by that time.** Nodding off, the lock, coffee and noticing a suspend all
  count with clocks that nobody can set. What you see asks `App::clock` for every picture.

On the ladder the focus is `Subject::Ladder`, and `world/src/ladder.rs` says where the camera
is. A window you raise there takes the focus, and `App::release` gives it back to the ladder.

The tests have a timedated of their own, on a bus of their own.

## The antenna

`world/src/sky.rs` decides which networks show, where each balloon hangs and what the antenna points
at. A network is a name and a kind (`Net`), so one that has your network's name but no password is another.
Places come from a hash of that, so they are the same every time. The saved ones get theirs first, in
reach or not.

`App` has a `Mast` (`antenna.rs`) with room for a `Tuner` (`tuner.rs`). Like a `Keeper` there are two.
`Network` (`backend/tty/network.rs`) needs a `LibSeatSession`, and asks NetworkManager on the system
bus. `Airwaves` in `backend/headless.rs` pretends, for `--sky`. Without one the radio is `Nested`, which
the box shows as out of order.

- **Nothing waits.** You ask with a `Wish`, and what comes of it is `News`. The line and the lever show
  only what `News` says, never what you asked for. `Mast::asked` is there to know whose news it is, so a
  failure that you no longer wait for says nothing.
- **It scans only while you hold it**, every 15 seconds. `Tuner::hold` says when that is, as only then
  could you be asked for a password.
- **The password** is an `Entry` of `guard.rs`, and goes to the tuner as a `Secret`. To show it, its letters are
  drawn one by one, so that it is never a string. The tag is in the overlay, which no photo and no tape has.
- **News while you are out** on the porch is kept until you are back in, as it has names in it.

What `Network` does with NetworkManager:

- **One look at everything** (`GetManagedObjects`) says how things are. Whenever a signal says that
  something changed there is another look, and only what is new becomes `News`. After a scan all of it
  does, or the balloons would go. Strengths change all
  the time, so those count only while you hold the antenna.
- **Wishes have a thread and a connection of their own**, without a time limit, as polkit may ask for a
  password. Only the last wish counts. What an earlier one left behind is deleted.
- **A new profile is in memory** (`persist`) until it works, and then goes to the disk (`Update2`). If it
  does not work it is deleted, also if the session ends before we know. It gets its UUID from us, so that we know it before anybody tells us
  where it is.
- **Why it did not work** is the reason in the device's `StateChanged`, which comes before the end of
  its connection. For a wrong password NetworkManager has no reason of its own. It asks for another
  one, and gives up with `NO_SECRETS` if there is none.
- **So we are a secret agent**, but only while you hold the antenna or wait for what came of it. It
  answers nobody but NetworkManager, only for the network you asked for, and with what you typed. That is
  also how a known network gets a new password. A password that another desktop keeps in its own
  keyring is not ours to read. You have to type it, and we do not save it.
- **With WPA3 it never asks.** The access point refuses a wrong password within a tenth of a second.
  NetworkManager 1.58 tries again for 25 seconds, and then says that it did not find the network. So
  `network/refusals.rs` listens to the kernel (nl80211), which passes on what the access point answered
  (SAE, status 15) to anybody. Once every access point of that name has, or one of them twice, we stop
  the try. A known network would also get its old password again and again. So once that was refused, what
  you type is tried with a copy of its profile that is gone once we leave it (`volatile`). Only if it gets us in do we
  write it to the saved one (`Renewal`), which is never touched before.
- **Without such a refusal** a network that it did not find, but that we hear, may be too far away
  or want another password. The world says both (`Why::Unmoved`),
  and gives you your tag back.
- **A password is never logged.** It goes from its `Secret` straight into the message. zbus does not wipe
  that, and nor do the bus or NetworkManager.

The tests have a NetworkManager of their own, which follows its published interface, on a bus of their
own. What they cannot know is whether the real one does, so somebody has to try it.

## Signing a slip

When polkit wants a password it asks the agent of that session. The world has a `Clerk` (`clerk.rs`)
with room for an `Office`. Like a `Machine` there are two. `Polkit` (`backend/tty/polkit.rs`) needs a
`LibSeatSession`. The other knows the word after `--signature`.

- **Nothing of ours allows anything.** For each try `Polkit` connects to polkit's own helper, at
  `/run/polkit/agent-helper.socket`. That is root, asks PAM, and tells polkit what came of it. We
  carry its questions to you and your answers back. Before polkit 127 there is no socket, and then
  there is no Pam either. Words say so, and `--agent` names another.
- **polkit waits for as long as its call to us does.** `BeginAuthentication` returns once you have
  signed, or fails once you refuse. A try that you put away is hung up on, and the request stays.
- **Only polkit may call.** Each call has to come from whoever owns its name on the bus.
- **It may start again,** and forgets us then. So do we what it asked, and register once more. If
  another program is the agent we wait until it is not.
- **If we crash** the bus tells polkit, which refuses what we had. Nobody can sign after that
  until there is another session.
- **What you type** is an `Entry` (`guard.rs`), as at the lock, with a `Secret` in it. It goes into the
  socket from there. The helper takes 510 bytes, and reads more as the next answer, so that is the most.
- **The focus stays where it was.** `App::slip_up` comes before it for every key, and for the mouse.
  Only the keyboard's focus is taken from the app, and `App::return_keyboard` gives it back. So
  nothing that you were at has to know of slips.
- **Who it is for** we ask the kernel: the file of the process, and the window that it descends from.
  A process of somebody else may not be looked into, and has only its name. One that you started
  could choose that, so if it runs as root by now the slip says no more than that.
- **Where you are out** `App::hide_pam` takes her away, and nothing of hers is in `Contents`. The tests
  compare those with and without a slip.

The board is drawn flat, after the boom mic. What is on it comes after the camcorder has its picture, so
a tape has a blank page.

Another agent from `--agent` is a `Helper` (`backend/tty/helper.rs`) as the portal is: it starts again if it
crashes, and ends with us. Its window is among the [prompts](#new-windows).

The tests have a polkit and a helper of their own, on a bus of their own. No test sees the real ones.

## The keyring's prompter

`Prompter` (`backend/tty/prompter.rs`) is another `Office`, so that the `Clerk` has a list of them and
each slip knows its own. It owns `org.gnome.keyring.SystemPrompter` on the user's bus, which
`userbus.rs` has, and speaks gcr's private protocol, `org.gnome.keyring.internal.Prompter`: a caller
begins, performs a prompt for each question with its properties, and stops. We call back
`PromptReady` with what you said, and `PromptDone`. It runs on a thread of its own, with zbus.

- **Unlike polkit, we hold the password and hand it over,** and nobody tells us whether it was right. It
  goes across in `sx-aes-1` (`prompter/exchange.rs`), as gcr does it: Diffie-Hellman in the 1536-bit group
  of RFC 3526, HKDF-SHA256 to 16 bytes, AES-128-CBC. The private key, the shared secret, the key and the
  password before and after padding are each in a `Secret`. So a program that watches the bus learns
  nothing, but one that asked does, whoever it is.
- **So only those we know may ask.** The bus tells us the caller's process, by a descriptor when it can.
  Its file (`/proc/PID/exe`) has to be `gnome-keyring-daemon`, `gcr-ssh-agent`, or `pinentry-gnome3`
  started by `gpg-agent`, and it and its directory root's and writable by nobody else. NixOS's
  `.NAME-wrapped` counts as `NAME`. That keeps out a program you did not install, not one of yours that
  runs one of those: anything that runs as you can ask GnuPG to sign, and its pinentry then asks us.
  The slip says for which file, and so for what.
- **The caller's words are theirs,** on a note of its own (`render/clerk.rs`), never on the form.
- **Each call has to come from whoever began,** by its unique name. A name that leaves stops its prompt.
- **The client drops a `PromptReady` that comes before it has the reply to `BeginPrompting`,** so we read
  the calls from a stream and reply to each ourselves before we call back, rather than with
  `#[interface]`. The properties we send are in a variant twice, as gcr-prompter's are.
- **`password-strength` is always 1.** With 0 the keyring asks whether to keep passwords unencrypted.
- **gcr-prompter takes the name by replacing whoever has it,** so we ask for it as soon as the bus is
  up, without letting anybody replace us. If another program has it, words say so.
- **A follow-up** is a prompt of the same caller after you handed something over, or of a pinentry of
  the same `gpg-agent`. `Access::follows` says so, and it comes up by itself if `App::busy_with_else`
  was not called since: a key for anything else, a click or a scroll.

The tests have a bus of their own (`bus/fake.rs`), and a client that does what gcr's does. One runs the
real `pinentry-gnome3` on it and reads back what it got, which shows that the exchange is gcr's. A
headless run with `--keyring WORD` has one that only pretends. No test sees the real keyring.

## The lock

Being locked out is `Stage::Locked` on the porch, or `Stage::Asleep`. The world has a
`Guard` (`guard.rs`), which works like `Power`: the lock pretends unless somebody gave it
a `Checker`. `Pam` (`backend/tty/pam.rs`) needs a `LibSeatSession`. The other one knows the
word after `--password-is`. So no test can ask the computer's own PAM.

- **Which kind** a lock is, `Guard::lock` says as you go out, and it stays that. Without
  `defenestrate` in `/etc/pam.d` or `/usr/lib/pam.d` it pretends, as PAM would go by `other` and refuse everybody.
  `App::locked` is the question whether a real one holds, also for the keys of a session.
- **What you type** is a `Secret`: a page of its own that is not swapped, not in core dumps
  and wiped before it goes. A lock that pretends keeps only a number. Single characters do
  pass through libinput, xkbcommon and the stack. There is no `Debug` for a `Secret`, and
  nothing that has one may be logged.
- **Checking.** `Pam` starts the program once more for every try, as a helper: `main` looks
  for `--check-password` before all else. The password goes through a pipe and the answer is
  the exit code. A PAM module that crashes takes only the helper along, where in the session
  it would open the lock. After 30 seconds the helper is killed. It answers one hidden
  prompt, and only calls `pam_authenticate`: that an account expired since is no reason to
  keep you out.
- **Late answers.** Every try has a number, and `Lock::shut` forgets it. A suspend calls
  that, and so does logind's `Lock` signal unless you are locked out already. logind's
  `Unlock` is ignored, as any program of yours can send it.
- **Suspended without a word**, say as logind was not there: `Round::turn` sees the
  clocks drift apart and calls `App::has_slept`, which locks and forgets a try from before.

The tests run the real PAM and the real helper by a directory of their own, with a module that is made for
it (`tests/pam_module`) and can also ask for more, crash or hang. Linux-PAM has `pam_start_confdir` for
that, which only tests are linked with. One of them looks for a password in its own memory and in the
log, once it has opened the lock (`stage/secrets.rs`).

## Rooms and the disk

You are in one room at a time, and only that one is built. It is watched with
inotify, and any change means reading the directory again and rebuilding the
room if it differs. The directory above is watched too: a deleted directory
sends nothing itself while a program still stands in it. If yours goes, you and
its windows move to the nearest one above that is left.

Reading a directory also counts the ways out of the one above, since `../` is a
lift if there are many. It stops counting as soon as there are too many.

A ride has no fade to hide the change of rooms. It happens while you face a
panel from inside the car, which looks the same in either room: the far end of
the car in the old one, and the door out in the new one (`world/src/lift.rs`).

Apps in other rooms keep running but are not asked to draw, unless they are on a
[display](#displays).

Not every room is a directory. A room is known by its `RoomId`
(`world/src/workspace.rs`): a directory, a workspace or the roof. Windows, portals and
messages remember one of those. Whatever needs a directory asks `RoomId::dir`,
which the other two do not have, so nothing there is scanned, watched or written.
`App::dir_for_apps` says where programs start. A workspace is built anew each time
you enter it (`Room::workspace`), and only its windows and its number tell it
from the next. `App::left` remembers where its way out leads.

The roof (`Room::roof`, `world/src/roof.rs`) is a room without walls, doors, a lamp or places for
windows, so whatever takes one for granted asks `Room::is_roof`. It is as big as its floor, and its
railing is what you walk into. It has coordinates of its own, and `Room::ground` says how far
below the lawn is. Getting there is a `Climb`, one of the `Journey`s: the picture is dark while
the rooms change places, and until then it can turn around. How far the hatch is open belongs to
`App`, as it shuts after you have arrived. What you see from up there is the same land as from the
home room's window (`render/outdoors.rs`), on all sides.

## Changing files

`disk.rs` knows nothing of the world, so that its tests can go through everything
that may go wrong. It checks nothing first that could change afterwards:

- **The right file.** A file you took is known by its device, inode and time of
  birth. After a rename we look at what arrived, and put it back if it is another
  file.
- **Not overwriting** is up to the kernel: `renameat2` with `RENAME_NOREPLACE`,
  or else a hard link, which also fails if the name is taken. A disk that can do
  neither is refused.
- **Copies** are written to a file without a name (`O_TMPFILE`), which gets one
  when it is complete. If we stop or crash before that, nothing is left. Disks
  without such files get a hidden `.part` file, which a crash can leave behind.
- **Saving** a photo or a tape is a copy like that, under the first free name.
- **A move to another disk** is a copy with everything that belongs to it, synced.
  The original goes only after that, and only if it did not change meanwhile.
- **The trash** follows the freedesktop.org specification, also on other disks.
  A disk that cannot have one is refused.

`disk/trash.rs` deletes and restores. Other programs change the trash whenever they
like, and anyone may write to a disk that you plug in, so it trusts no name:

- **Which trash.** The one in your home, and per disk `.Trash/UID` and
  `.Trash-UID`. Each must be yours, and none of its directories a symlink. A
  job opens them once and does everything relative to them, so nobody can swap
  one. Between jobs nothing stays open, or the disk could not be unmounted.
- **Notes** (`.trashinfo`) may be missing, broken or hostile. One that leads out of
  its disk counts as missing. That thing can be deleted but not restored.
- **Deleting** first renames the thing into the trash's `expunged/`, and looks at
  what arrived. If it is not what you were shown, it goes back. Then its note goes,
  and then its contents, by open directory, never through a symlink nor into
  another mount. If something is mounted in it, it stays whole. What a crash left
  in `expunged/` goes the next time you delete something.
- **Shaking and burning** are two ways to ask for the same: both give what the can holds to
  `App::erase_all`. The flames are only a show. They neither wait for the worker nor end it.
- **Restoring** is a rename that refuses a taken name. A file may go to another
  disk, by the same careful copy as above. A directory may not.
- **`directorysizes`** is replaced as a whole once something was deleted.

Looking at the trash happens on other threads, one for each disk. They only read,
and nobody waits for them, so a disk that hangs is just left out. inotify says
when to look again. A real run looks on all mounted disks. A headless one knows
only those listed in the file for `--mounts`, and without that deletes nothing.

Another thread does all the changing in turn, and reports to the event loop. Quitting stops
it between two chunks and waits for that. Nothing new starts while you are locked
out. What was under way finishes, and you hear of it once you are back in.

## New windows

A new window gets the spot `Carried`, which means that you have it with you. The
hands know the number of the window they hold, and every other carried window is
in the bag (`luggage.rs`). Three kinds go elsewhere: one with a card takes its
place, the tablet's terminal goes on the tablet, and the terminal you start with
on a wall. Which is which we tell by process, as above. For a window that needs
[X11](#x11) we first have to ask whose it is.

It is announced with its first picture rather than when it opens, since only then
does it have something to show, a title, and a parent if it is a dialog.

Something you opened with T or from the cabinet comes to your hands if it can be
matched to what we started, by process or by activation token, within ten seconds
(`App::ask_for`).

**Dialogs of another app's window** name that with xdg-foreign. Smithay keeps the names and
tells us as for any dialog (`App::adopt`), often before the first picture, but not always. If
it is later we take back what we said about the window, and it gets the keyboard then, if you
type in the one it belongs to (`App::asks_over`).

**Prompts** we know by app ID (`prompts.rs`). Each on the list was seen on a virtual computer,
or read from its source where it says so. What a window's size or title is like proves
nothing, so neither counts. They wait in `Luggage::prompts` until your hands may change what
they hold (`App::see_to_prompts`), and until then they are neither in those nor in the bag.

A prompt often comes from a program that the bus started, perhaps before your first
terminal is there. By process alone it could be that terminal, so we take such a guess back
once the window has said its name (`App::mistook`).

The room a window came from only appears in the text. We find it by following its
process upwards to one that has a window here, or that we started.

The corner of the bag is drawn near and small, like the tablet
(`Corner` in `world/src/bag.rs`).

## The home room

Every room's front wall and side walls are in the same place, so the home room
is the usual one with its back wall moved (`Room::floor`) and a second area, the
foyer, behind that (`world/src/home.rs`). Its one inner wall, the one with the
arch, is all that can hide something from the crosshair (`Room::in_sight`).

The gun's portal belongs to the program, not to a directory: rooms are rebuilt
from the disk, and it is not on the disk. Only one is open at a time.

The porch is a scene of its own (`world/src/porch.rs`, `render/porch.rs`). While
you are out there `App::outside` holds, the frame leaves out the room, and nothing
in the room moves on: focus, trips and what you carry stay as they are, and you
find them again if you turn back. Coming in by the door or getting up from the bed
lets go of the focus, and a match or a fire ends as you go out. No app gets keys,
clicks or requests to draw. Anything new that gives an app the keyboard must ask `outside` first.

Being asleep is a stage of the porch (`Stage::Asleep`), so `outside` holds for that
too, and all of the above. The bedroom you wake up in is the home room of an empty
directory (`Bedroom`), whose picture says nothing of your own.

Whether it is time to nod off or to sleep goes by the clock, in the event loop
(`App::doze`), as nobody asks a hidden window for pictures. All input goes through
`App::stirred` first, which says whether it only woke you. Apps ask to keep the
screen on with `zwp_idle_inhibit_manager_v1`. `App::busy` is what keeps you awake: those, and
a cup of coffee (`coffee.rs`), which `App::watch_eyes` takes away once it is an hour old. Its
steam never asks for a new picture (`App::coffee_moving`). The candle's flame does, but only
while you can see it (`App::matches_moving`), and neither keeps you awake. A headless run nods off only if
`--sleep-after` or the step `nod` says so.

Logging out sends every window a normal close request and quits once none are
left. An app that has not closed within a few seconds keeps you in. The bed, the
window and the red button only pretend, unless the world was given a
[computer](#turning-the-computer-off). The lock and the alarm clock are
[real](#the-lock) only if somebody can check a password.

Other rooms have a view painted on the wall. The home room's window is a hole,
with a sky, a lawn and the outside of the building behind it
(`render/outdoors.rs`). They are part of the room's own shapes, so jumping only
moves the camera (`world/src/jump.rs`).

What you throw out (`Flight` in `world/src/carry.rs`, drawn by `render/flying.rs`) is
really out there, behind a view that may only be painted on the wall. So
`Scene::fly` draws it over that view, and then clears the depth and puts back only the
depth of the view. The room comes after that and covers all but the opening. What is
still indoors is drawn a second time, with the room's depth. The bars of a painted
window are not part of the room's shapes, since its halves open.

## The server room

`world/src/units.rs` says what a unit is: its kind, whose it is, how it is doing and what light that
makes. `world/src/hall.rs` has the room: rows of racks, what in them is no server, what you
cannot walk or see through, the way to a rack, and the floor plan. `world/src/front.rs` has the front of a
server: where its display and buttons are, which ones its kind has, and all it says. `world/src/console.rs`
has the log on a console, and how its drawer opens. None of them
knows where units come from, and there is no D-Bus in them.

`Allotment` gives each unit a place. The first units of a side are sorted, with some open places
after each kind. From then on `follow` only fills open places and leaves holes, so that nothing moves. With no
place left for a kind it gets another rack, at the end. The size of the room comes from the number of
racks (`Hall`), and if that changes while you are in there `App::refit_hall` builds it anew around you.
`RoomId::Servers` is neither a directory nor a workspace, and its room has no `slots`, so
whatever hangs windows has to ask whether any can (`RoomId::hangs_windows`).

`servers.rs` has the units. Made-up ones come from `App::make_up`: in a window, or with `--units`
in a headless run. `MadeUp` switches those. Real ones come from a `Watcher`, and there is one only in a session. `Units`
(`backend/tty/units.rs`) needs a `LibSeatSession`, like all that touches the computer. What follows all of
them only reads.

- **The system and you have a thread and a connection each**, so that one that hangs holds up
  neither the other nor the world. Yours is on your own bus, so without that there are only the
  system's. All of a side's units come at once as `News`, and only if something is different.
- **It reads both lists again** rather than follow each signal: `ListUnits` 100 ms after the first
  change, which takes a few milliseconds. `ListUnitFiles` keeps systemd busy for a fifth of a second. So
  that one is only asked for as it connects, and when systemd says that files have changed.
- **It rests while you are away.** `App::watch_units` tells it whether you are at home or in the
  server room. A minute after you left it hangs up, and systemd announces nothing for our sake.
- Each side is sorted when its first units come, whichever that is.
- The tests have a systemd of their own on a bus of their own.

One unit at a time is looked at closely or switched in `backend/tty/units/closely.rs`:

- **`Watcher::look`** is for the server in front of you, again whenever it changes. What comes back are
  `Details`, and until then its buttons do nothing. Each side has a thread for that, which skips to the
  last one that was asked about.
- **`Watcher::ask`** has a thread and two connections for each `Wish`, as an earlier one may still wait
  for your signature. One has a time limit, and is for questions. The other has none, and is for
  `StartUnit`, `StopUnit` and `RestartUnit` with `ALLOW_INTERACTIVE_AUTH`, as polkit may ask you. Jobs
  that end are read all that time, as many of them would hold up the answer. All questions come first,
  so a systemd that hangs is noticed before it is asked to do anything.
- **How it ended** comes from `JobRemoved` and from the unit after that. In case that signal is missed, it
  looks each second whether the job is still there.
- **What your session hangs on** is found by asking, and again at each press. `Ours` and
  `Near::needed` have what we cannot do without: the units that hold the bus, logind, polkit, your
  own bus, and this process with all that started it, and the mounts under your home and this program,
  also if something mounts them only when needed. A login on a terminal is in a scope of its own, so
  services that have one of those processes as their main one count too.
  Whatever stops one of those has a `Guard::Covered`: `Near::guard` follows `RequiredBy`, `BoundBy`, `ConsistsOf`,
  `SliceOf` and such from the unit. To start one it follows what that pulls in, and if anything in there
  conflicts with what we need, has a `SuccessAction`, or is a target that systemd itself gives such a
  meaning, it is `Guard::Sealed`. So it is if what stops has such a thing happen, or start, after that. If that
  only happens when it fails, it is a cover, and so is a lookup that fails.
- **The press says whether you lifted the cover.** If there is one that you have not seen, as things
  have changed, nothing is done.
- polkit's request names this process, and `App::hand_in` knows by `Servers::asks` that you have just
  pressed something. So the slip comes up by itself, as for the clock.

A log is read in `backend/tty/units/journal.rs`, which is part of `Units`:

- **`Watcher::read`** runs `journalctl --follow` for one unit, and `read_older` another one that goes
  backwards from the oldest line there is, by its cursor. They run for as long as a drawer is out, and are
  killed once you leave. What they say comes as `News::Log` with the number of the reading, so that what is
  left of an earlier one is ignored.
- **`--output=export`** has every field as it is, with its length if it is not plain text. So there is
  nothing to unquote. `Line::new` takes out whatever would tell a terminal to do something.
- **Not too much at once:** what comes in within 100 ms is one piece of news, so there are at most ten new
  pictures a second. `Log` keeps 20,000 lines while it follows, and 60,000 if you go back. If even more come
  in while it stands still, it leaves out the newest, and is read again from the end when you follow
  (`Log::is_torn`).
- **Rows are numbered by their line,** and older lines get smaller numbers. So what you look at stays where
  it is, whatever comes in before or after it.
- **If your account may not read it,** `journalctl` says so among its errors, but not with such an output. So a
  second one, which shows no lines, is asked for that.
- The tests run the real `journalctl` on a journal of their own, made with `systemd-journal-remote`.

How they are drawn:

- **A rack's front is one picture** (`Face::Bay`), painted once with all of its servers. There are
  two: a small one without lettering for most, and one that you can read for those within 2.3 m.
  Only a new name, tape or word on a display has one painted again.
- **The server in front of you** is painted once more over that, with a pixel of the picture for
  each of its own (`Detail::Front`).
- **The screen of a console** is one picture as well (`Face::Console`), painted anew for each new row. Its
  letters are from a font where all are as wide (`Text::even`).
- **Lights are not in it.** They are shapes over it, which shine at night. Nor is a server that sticks out:
  that is a small picture of its own in front of the rack's.
- **Flashing** is four steps a second (`units::step`), and the units take turns in four groups. A picture is
  asked for only at a step, and only with such a light in front of you (`App::hall_moving`). In
  between, and in every other room, nothing is drawn for it.
- Racks that face away or are behind you are left out.

## Order of work

1. Skeleton: done
2. A room to walk in: done
3. A terminal to type in: done
4. Files: done. Doors and portals that lead somewhere, signs, an openable
   cabinet, rooms that follow changes on disk, moving, copying and trashing by
   hand, and going through the trash and emptying it.
5. Windows: done. Menus and dialogs, carrying, throwing them out
6. The way home: done. The portal gun, the foyer and logging out, the bed,
   shutting down and locking. They only pretend outside of a session. A bag with the gun and a tablet, where new windows go.
   Nodding off, which locks
7. Applications: done. The Rolodex
8. Notifications: done. The beeper
9. A real session: under way. Displays that come and go, input, switching
   terminals, a login entry and a NixOS module, turning the computer off and
   suspending it, a lock that locks, the user's bus with portals and the keyring, setting the
   time
