# Defenestrate

A toy Wayland compositor you walk around in. Read `docs/design.md` for how it
should look and feel, and `docs/architecture.md` for how it is built.

## Commands

Inside `nix develop` (or direnv):

- `cargo run -- PATH`: open it in a window
- `cargo test --workspace`: includes tests that run the real program headlessly
- `cargo clippy --workspace --all-targets -- -D warnings`
- `nix fmt`
- `nix flake check`: all of the above in a sandbox. Run it before a PR. New
  files must be known to git (`git add -N`) or the flake does not see them.

No test runs `--session` with real devices. Ask the user to try it on a real computer after a new
Smithay, a change to `backend/tty/drm.rs`, `mod.rs` or `input.rs` there, or to how you log in
(`nix/module.nix`). Never do that yourself. What to try, from a login screen and from a terminal:

- It shows a picture, and the keyboard, the mouse and a touchpad work.
- Ctrl+Alt+F2 and back. Plug in a display and unplug it, also the one you look through.
- Lock it. A wrong password does not open it, and the right one does, also after another terminal.
- Suspend it, and wake it up. Every screen is back, and it is locked.
- The clock on the wall and the button that turns the computer off.
- `pkcheck -u -p $$ -a org.freedesktop.policykit.exec` in a terminal, which only asks, and Super+P:
  sign it, sign it wrong, refuse it, and lock the computer while it waits.
- Your own keyring, keys and GnuPG, which ask Pam: lock the login keyring in Seahorse and open it,
  `ssh-add` a key with a passphrase, and `gpg --sign` with a wrong passphrase first. Tick the box
  once, and refuse one.
- The Wi-Fi, from the antenna on the roof, after a change to `backend/tty/network.rs`: your networks are
  there, connect to one and disconnect, a new one with a wrong password first, the lever, and the
  airplane key. Lock it while it connects. A wrong password has to come back within seconds, with WPA3
  and with WPA2, and so has a saved one that the access point has changed since.
- The server room, beside the bed: the units are those of `systemctl list-units` and `systemctl --user
  list-units`, and `systemd-run --user sleep 20` in a terminal comes and goes on your side.
- Its buttons: turn off a `systemd-run --user --unit=nap sleep 999`, without a signature. Turn something
  harmless of the system's off and on again, such as `cups.service`: sign it, refuse it, and walk away
  while it waits. `dbus` has a cover, as do `user.slice` and the mount of your home, and `poweroff.target` has
  no buttons. Lift a cover, but do not press.
- Its consoles: the `>_` button of something that writes a lot, such as `NetworkManager.service`, and of one
  of yours. They say what `journalctl -u` and `journalctl --user-unit` do. Scroll up until before the
  computer started, search for something old, and go on with Left and Right. Lock it with a drawer out. Once
  you leave one, `pgrep journalctl` finds nothing.
- The clipboard: copy between Firefox, a file manager and a terminal, also an app with X11, and paste
  after the first has quit. A password from KeePassXC is an envelope, and is gone once it clears it. Lock
  it, and nothing of it shows or pastes.
- Ctrl+Alt+Backspace ends at the login screen, or at the terminal.

## Which kind of test

- Something you do and what comes of it: a world in the same process, in
  `crates/defenestrate/src/stage/`. Start there, and read `a_hung_app_is_left_behind_the_second_time`.
  It takes a tenth of a second, and a busy computer changes nothing. Aim by name
  (`world.click_on(Target::Bed)`), let time pass with `world.pass(..)` or `world.until(..)`, and
  look at the world itself (`world.stage.app`) or at what it has drawn (`world.seen()`). There are
  no screenshots. Add a `Target` if yours is missing. Everything goes inside `alone(|| ..)`, which
  gives the test a process and a home of its own.
  The apps in there are little ones in the same process. `World::with_real_apps` starts them as
  programs instead. That is for what depends on the process: who owns a window, where it starts,
  how it exits, being killed. Read `src/stage/cards.rs`
- What a session does with its screens, terminals and keys that always work: the same, in
  `src/stage/session.rs`. It has the real `Round` and `Card`, and a card and a terminal that pretend.
- Whether something that is in `Contents` is drawn: `src/render/tests.rs`
- What a finished picture looks like, or the options of a run: `tests/headless.rs`, with the
  steps of `--do`

What is not ours stays out of these:

- Something with a published spec (D-Bus, Wayland, the X11 protocol): a fake that follows the
  spec, and no real program
- Something whose behaviour we only observed (`xwayland-satellite`): one real test for each thing
  we rely on, without a world
- What we pass to another program (the arguments of `ffmpeg`): a small test that runs just that
  program and looks at what comes out, without a world or a virtual machine

Wait for something to happen, never for a time. A time limit is only for when something is broken.

Whatever asks how long ago something was does so with `ticks::now` and `ticks::since`, and sets a
timer with `ticks::after`. Clippy refuses the others, unless the module keeps to real time and says why.

## Seeing a change

Look at a picture rather than guessing:

    cargo run -- PATH --headless --do "windows 1; look -90 0; click; wait 600" --screenshot /tmp/shot.png

`key t`, `room PATH` and `workspace N` (wait until you are there) and `look X Y` cover most of
getting around. From the entrance at home `look 387 -286; click; roof` takes you up to the roof and
waits until you are there. `nod MS` nods off as if that began so long ago: `nod 12000` is
asleep, which is the quickest way to lock. `coffee MINUTES` has you hold a cup that old, and
`coffee 60` has it wear off. The steps are listed in
`crates/defenestrate/src/backend/headless.rs`. While walking, a typed
T opens another terminal, so check that a click hit its window before typing.

Every clock stands still at 10:10 on 2026-12-31, so that pictures can be compared.
`--time "2026-12-31 17:20"` and the step `time 17:21` put them at another time. From 18:00 it gets dark, and by 19:00 it is night: the lamps are on
and everything indoors is warmer, apps too. `--night never` keeps it day.

A second `--display WxH[@SCALE]` puts a monitor on the desk at home, and
`screenshot 2 FILE` shows that display. `plug WxH[@SCALE]`, `unplug 2` and
`display 2 WxH[@SCALE]` change them on the way. `display 1 WxH[@SCALE]` changes the main one,
and `size WxH` the picture.

`--clock steps` has only the steps move the clock: `wait 60000` takes no time, and nothing is
drawn but screenshots. The clock goes by itself again once the run starts a program, and always does
with a bus or X11. The tests in `tests/headless.rs` all use it.

`--cues` has the clock stand still for programs too. They have to say when they are done, as the
little app in `tests/little_app` does, or end. The step `cue NAME WORDS` has the one with that
name do something: `cue log open`, `another`, `hang`, `wake`, `exit 3` or `start other
LITTLE_APP_WAITS=1`. They are listed at `LittleApp::cue`.

`--tapes raw` makes tapes without `ffmpeg`: the pictures and the sounds as they are, on the clock that
stands still. `Tape::open` in `tests/headless.rs` reads one.

`--state DIR` lets a headless run remember whether your ear buds are in and the lamps are warm.
Without it nothing is kept.

`copies foot | Buy balloons` puts a page on the clipboard as if that app had copied it, `\n` and all.
After the bar also `secret`, `picture PATH` or `files PATH PATH`. From the
gun in an empty bag `scroll -1; wait 500; right-click` holds the clipboard up.

`--volume 40` gives a headless run something to turn up, which only pretends: it never
touches your volume. `key volume-up`, `volume-down` and `mute` press the keys, `volume 70` or
`volume muted` is another program, `output Headphones 30` plugs those in, and
`volume-is 45` waits for a level.

`--yells 100` has everything that flies out of a window hit somebody, who yells: `hit` in
`--sound-log` instead of `throw`. A headless run hits nobody without it.

`--mic` gives a headless run a microphone, which only pretends: it never touches yours.
`listen Firefox OBS` are apps that record from it, and `listen none` ends that. `key m`, or
`key mic-mute` anywhere, mutes it. `mic muted` and `mic unmuted` are another program, `mic slow
900`, `mic refuses` and `mic fine` say what the sound server is like, and `mic-is muted` waits.
Look at the boom mic with `look 198 -119`.

`--battery 72` gives a headless run a battery, which only pretends. The steps `battery 14`,
`battery 14 charging` and `battery none` change it. Without them there is none.

`--password-is WORD` gives a headless run a real lock that opens for that word. The step
`lock` says what it is like, such as `lock slow 900`, `lock broken`, `lock says No more
tries`, `lock gone` (no PAM service) or `lock shell` (started from a terminal), and
`lock now` is logind asking for it, and `lock slept` a suspend that logind did not announce.

`--time-log FILE` gives a headless run something that could set the time: it writes down `move 62`
(minutes), `sync on` and `sync off`. The step `timedate` says what it is like: `timedate refuses`,
`timedate no agent`, `timedate slow 900`, `timedate half` (what it does to network time does not
last) or `timedate fine`, and `timedate sync off`, `on` or `none` is another program. `key w 2600;
look 0 -600; click; wait 1800` takes you up to the clock in an empty room. `press` and `let-go`
are the left button, for turning its hands.

`crates/defenestrate/tests/little_app` is an app with a menu and a dialog, for
tests that need one. `little_x11_app.rs` is one that needs X11, for the tests of the real
`xwayland-satellite` in `src/x11/satellite.rs`. What the world does with such windows is tested in
`src/stage/x11.rs`, without one: `world.with_x11()`. A headless run has no X server without
`--x11 own`.

`--units 590` gives a headless run that many made-up units in the server room, and `--units FILE`
those in a file, with lines such as `system cups.service running`, `yours tea.timer there` or
`system dev-sda.device there Fast Disk 9000`, which ends in what it is. Without
it that room is shut. The step `unit cups.service failed` changes one or adds it: `running`,
`there`, `off`, `changing`, `failed`, `template`, `masked` or `gone`. `covered`, `sealed` and `bare` are
what its buttons are like once you look at it anew. The step `systemd` says what becomes of switching
one: `systemd slow 900`, `refuses`, `no agent`, `fails`, `silent` or `fine`. Logs are made up, too:
`log cups.service says It is ready`, `warns` or `fails` adds a line, and `log barred` is an account that may
not read the system's, until `log fine`. From the entrance at home
`look 720 0; click; wait 2500` takes you there, and `look -262 50; click; wait 900` to its floor plan, or
with 590 units `look -168 20; click; wait 900` up to a server, and then `look 560 -45` onto its large button or
`look 246 88` onto the one for its log.

`--signature WORD` gives a headless run somebody who needs your signature, which is that word:
it only pretends. `asks clock` and `asks foot | Do it | org.example.do` (who, for what and the
action) are slips, and `key p` or `chord super p` with `--release-key super` brings one up. The
step `office` says what it is like: `office slow 900`, `mute`, `broken`, `says Two tries left`,
`finger`, `code 123` (a second question), `signers 3` or `fine`, and `office withdraws` and
`office closes` happen now.

`--keyring WORD` gives a headless run a keyring whose password is that word, which asks through Pam
as the real one would: it only pretends. `prompt keyring`, `ssh`, `gpg`, `new` (typed twice) and
`question` are access requests. A wrong word asks again with a warning, and so does `prompt again`
for the last one given. `prompt stranger` is a program that she refuses, and `prompt gives-up` has
the first that asked no longer want it.

`--sky FILE` gives a headless run Wi-Fi networks, which it only pretends. There is one on each line, such as
`72 known password: Office`: how strong it is, any of `known`, `password` and `account`, and its name.
Every password is `balloons`. The step `sky` says what the radio is like: `sky slow 900`, `sky far`,
`no address`, `no answer`, `broken`, `refuses`, `mute` or `fine`. `sky radio off`, `blocked`, `missing`, `silent`,
`on NAME`, `off`, `page URL`, `comes LINE`, `goes NAME` and `changes NAME` (its password) happen now.
To take the antenna go up to the roof, and then `wait 400; key w 900; wait 50; look 0 60; wait 50;
click; wait 500; look 0 -60`. `key right` swings it to the next balloon and `key enter` clicks.

`--power-log FILE` gives a headless run something that stands in for the computer: it
writes down `off` and `sleep`. The step `power` says what it is like, such as
`power refuses A cake is in the oven`, `power battery` or `power lid`.

## The website

`site/` is https://calebstew.art/defenestrate/ as it is, with nothing to build.
`.github/workflows/pages.yml` puts it there from `main`. When something it shows or
says changes, change it too, and take its pictures again:

    nix develop -c nix/site-pictures.sh [NAME...]

Look at them before you commit. `nix/site-card.html` says how to make `site/card.png`.

## Rules

- `crates/world` stays free of Wayland and GPU dependencies.
- The user's files change only when they drop one into a filing cabinet (move or
  copy) or into the trash can, or restore one from the trash. Only
  `crates/defenestrate/src/disk.rs` and the module `disk/trash.rs` in it do that.
  They never overwrite. They delete for good only what is in the trash, when the
  user shakes the can out of the window, drops a lit match into it or chooses "Delete
  forever", and the original of a move to another disk, once its copy is complete.
- A photo or a tape dropped into a cabinet becomes a new file there. Until then it
  is in memory, or a file without a name in the cache directory. A tape on the clipboard has a
  name there for as long as its page is.
- What a password manager marks as secret is never read. What is on the clipboard is never
  logged, and no page of it is handed out while you are locked out or asleep. An app that still has its own
  copy goes on giving that to others, which we do not see.
- Tests that reach the disk use temporary directories and their own
  `XDG_DATA_HOME`, and never look for trashes on real disks. A headless run sees
  only your home's trash and deletes nothing for good, unless `--mounts FILE`
  lists the disks it may look on. Always give it a `HOME` and `XDG_DATA_HOME` of
  its own before you do.
- Only a session turns off or suspends the computer. The code for it is in
  `backend/tty/logind.rs`, which needs the seat of a real terminal. Do not add another
  way to make one. Never try it on a real computer yourself.
- Only a session sets the computer's time, or whether it comes from the network. The code for it
  is in `backend/tty/timedate.rs`, which needs the seat of a real terminal too. Never try it on a
  real computer yourself. Tests have a timedated of their own.
- Only a session talks to NetworkManager. The code for it is in `backend/tty/network.rs`, which needs the
  seat of a real terminal too. Never try it on a real computer yourself, nor `nmcli`: nobody's connection
  is to drop because of a test. Tests have a NetworkManager of their own. Wi-Fi passwords stay in a
  `Secret` and are never logged.
- Only a session uses your D-Bus bus (`backend/tty/userbus.rs`). Headless runs refuse it,
  and tests have one that is none (`bus/fake.rs`), with `world.plug_in()` on the stage. Never try a
  session's bus on a real computer yourself.
- Only a session checks your password, in `backend/tty/pam.rs`. Tests never ask the PAM of
  the computer they run on: theirs goes by a directory of its own (`pam/pretend.rs`), which the
  program has no way to name. Never lock a real computer to try it. A password is never logged, nor kept outside of a `Secret`.
- Only a session is a polkit agent, in `backend/tty/polkit.rs`, which needs the seat of a real
  terminal. Tests never ask the polkit of the computer they run on: theirs has a bus and a
  helper of its own. Never register one, or call `pkexec` or `pkcheck`, on a real computer yourself. What
  an app says of itself, such as a title, never goes on a slip. Keys typed on one never reach
  an app, and nothing outside tells that one waits.
- Only a session is the keyring's prompter, in `backend/tty/prompter.rs`, on your bus. It hands
  passwords over, so it refuses whatever it does not know by its file. Tests have a bus of their
  own, and run nothing but `pinentry-gnome3` on it. Never own `org.gnome.keyring.SystemPrompter`,
  or ask your keyring, `ssh-add` or `gpg` for anything, on a real computer yourself.
- Only a session looks at the computer's systemd units and yours, switches one or reads the journal, in
  `backend/tty/units.rs` and below it, which needs the seat of a real terminal. Do not add another way.
  Headless runs have made-up ones (`MadeUp` in `servers/front.rs`), and so has a run in a window.
  What your session hangs on keeps its cover, found by asking and not by a list of names, and what turns
  the computer off keeps its blind plate. Tests of the real thing
  have a systemd of their own on `bus/fake.rs`. Never start, stop or restart a unit on a real computer
  yourself, nor read its journal: `journalctl` only gets a `--file` or `--directory` that a test made.
- Tests never change the volume of the computer they run on. `volume/tests.rs` has a sound
  server of its own.
- Tests never touch the microphone of the computer they run on, nor ask who listens to it.
  `microphone/tests.rs` has a sound server of its own, and headless runs only pretend. The
  light on the boom mic shows what the server says, never what was asked for.
- niri is GPL and this is MIT: learn from it, but do not copy its code.
