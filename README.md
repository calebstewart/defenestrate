<div align="center">

# 🪟 Defenestrate

**A desktop you walk around in.**<br>
It's obnoxious and dumb, but it's funny and entertaining.<br>
[Fall past its website](https://calebstew.art/defenestrate/)

![Runs on Linux](https://img.shields.io/badge/runs_on-Linux-3f7d6e?style=flat-square)
![Speaks Wayland](https://img.shields.io/badge/speaks-Wayland-c9553a?style=flat-square)
![Daily driver: no](https://img.shields.io/badge/daily_driver-no-c526a3?style=flat-square)
[![License: MIT](https://img.shields.io/badge/license-MIT-8a5a3b?style=flat-square)](LICENSE)

<img src="site/pictures/home.png" alt="A cozy low-poly room with doors named after directories, a portal, a terminal hanging on the wall and a rack of coloured guns" width="850">

</div>

Defenestrate is a Wayland compositor that turns your computer into a
first-person 3D world. Your apps are real, working windows, and they hang on the
walls. To close one, you throw it out of the window.

| On your computer | In here |
| --- | --- |
| 📁 Directory | A room, with a door to each subdirectory |
| 🔗 Symlink | A portal |
| 📄 Files | Folders in the filing cabinet |
| 🖥️ App | A window on the wall |
| ❌ Closing an app | Defenestration |
| 📋 The clipboard | A clipboard in your bag, with a page for everything you copied |
| 🎤 An app that listens to you | A boom mic that gets into the picture |
| 🔏 Something that needs your password | Pam from the front office, with a permission slip |

<table>
  <tr>
    <td width="33%"><img src="site/pictures/throw.png" alt="A terminal tumbling towards the open window"></td>
    <td width="33%"><img src="site/pictures/portal.png" alt="A room at night with a moon in the window and a swirling magenta portal with a small house in it"></td>
    <td width="33%"><img src="site/pictures/bag.png" alt="Looking down into a bag with a portal gun, a Rolodex, ear buds in their case, a thermos, a folded map, a clipboard, a tablet and a terminal in it"></td>
  </tr>
  <tr>
    <td align="center">Closing a terminal</td>
    <td align="center">Going home</td>
    <td align="center">Finding your other terminal</td>
  </tr>
</table>

> [!WARNING]
> **This is just a silly toy.** The goal is to be funny, not useful. In a window the
> lock protects nothing. Your files are real, though: move one to another cabinet or
> drop it in the trash can, and that happens on disk too. In a window, shutting
> down and sleeping only pretend. With `--session` they turn off and suspend your
> computer.

## 🚪 Come in

You need Linux (x86_64 or aarch64), a Wayland desktop, and
[Nix](https://nixos.org/download/) with
[flakes](https://wiki.nixos.org/wiki/Flakes) enabled. It opens as a window on
your desktop.

```sh
nix run github:calebstewart/defenestrate
```

You start in your home directory. Add `-- ~/some/directory` to start elsewhere.

<details>
<summary><b>Build it from source</b></summary>

```sh
git clone https://github.com/calebstewart/defenestrate
cd defenestrate
nix develop
cargo run -- ~/some/directory
```

</details>

It can also run without a desktop around it. This is new and rough: log in on another
terminal with <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F3</kbd>, and add `-- --session`.
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Backspace</kbd> quits at once.
There, jumping out of the window turns the computer off, and the bed suspends it. The
lock only takes your password if there is a PAM service called `defenestrate`, which the
module below sets up. Without one anything opens it, and it says so.

So far it has only been tried on NixOS.

Apps that need X11 run with
[xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite), which the Nix package
brings along. If you build it yourself outside `nix develop`, install that and Xwayland.

### On the NixOS login screen

Add this repository to your flake's inputs, and to a system's modules:

```nix
# inputs
defenestrate.url = "github:calebstewart/defenestrate";

# modules
inputs.defenestrate.nixosModules.default
{ programs.defenestrate.enable = true; }
```

Then pick Defenestrate on the login screen. Your default session stays what it was, though
a login screen may remember what you picked last. If you are back at once, the reason is
in `~/.local/state/defenestrate/session.log`.

Apps get a file picker when they ask for one. To have them remember passwords too, turn on
a keyring, unless your desktop already has. Your login unlocks it:

```nix
services.gnome.gnome-keyring.enable = true;
```

When something takes your password, such as setting the computer's time from the clock on the
wall, Pam from the front office holds out a slip for you to sign.
`programs.defenestrate.polkitAgent` chooses another program for that, or none.

> [!CAUTION]
> **The lock is real here, but new.** It opens for your password, also when the computer
> wakes up. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F1</kbd> to <kbd>F12</kbd> still show other
> terminals, so log out on those. If you start `defenestrate --session` from a terminal
> yourself, a crash leaves that open.

## 🎮 Controls

Click first, to capture the mouse.

| Key | What it does |
| --- | --- |
| <kbd>W</kbd> <kbd>A</kbd> <kbd>S</kbd> <kbd>D</kbd> | Walk, or run with <kbd>Shift</kbd> |
| Click | Go through a door, open the cabinet, type in a window |
| Tap <kbd>Right Ctrl</kbd> | Stop typing. Tap again to get the mouse back |
| <kbd>F</kbd> | Fill the screen with a window, also just after you stop typing in it |
| <kbd>T</kbd> | Open a terminal |
| <kbd>E</kbd> | Pick up a window, or hang it up |
| <kbd>Q</kbd> | Throw a window out |
| <kbd>Tab</kbd> | Look in your bag |
| <kbd>R</kbd> | Read your notifications on the beeper |
| <kbd>V</kbd> | Lift the Walkman, to change the volume. The keyboard's volume keys work too |
| <kbd>M</kbd>, or click the boom mic | Mute your microphone while an app listens. The keyboard's microphone key works too |
| <kbd>P</kbd>, or <kbd>Super</kbd>+<kbd>P</kbd> while you type | Read the slip that Pam holds out. Your password is your signature, in a session of its own |
| <kbd>Tab</kbd>, <kbd>7</kbd>, right-click | Put your ear buds in, to stop the background sound |
| <kbd>Tab</kbd>, <kbd>0</kbd>, right-click | Pour a coffee, which keeps you from nodding off for an hour |
| <kbd>C</kbd> | Throw the coffee out |
| Click the cord of the lamp | By night, choose white light instead of warm. `--night` says when night is |
| Click the clock on the wall | Climb up to it. Pull its plug, turn its hands and click its red middle to set the computer's time, in a session of its own |
| <kbd>Tab</kbd>, click the clipboard, right-click | Flip through what you copied. Click a page to paste it next |
| Wheel | Switch what you hold |
| Right-click | Use what you hold, such as the portal gun or a window. With a file, a photo or a tape you can add it to your clipboard |

`--help` gives away some of the rest.

## 📚 Read more

- **[Design](docs/design.md)**: how it looks, feels and behaves
- **[Architecture](docs/architecture.md)**: how it is built, and why
- **[Sound credits](crates/defenestrate/assets/sounds/SOURCES.md)**: where the noises come from

## License

[MIT](LICENSE)
