{
  lib,
  craneLib,
  pkg-config,
  makeWrapper,
  dbus,
  ffmpeg-headless,
  foot,
  dejavu_fonts,
  makeFontsConf,
  util-linux,
  libgbm,
  libglvnd,
  libinput,
  libxkbcommon,
  linux-pam,
  mesa,
  pinentry-gnome3,
  seatd,
  systemd,
  udev,
  wayland,
  xdg-utils,
  xwayland-satellite,
}:
let
  common = {
    pname = "defenestrate";
    version = "0.1.0";

    # An explicit file set, so a local target/ is not copied into the store.
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../crates
      ];
    };
    strictDeps = true;

    nativeBuildInputs = [
      pkg-config
    ];
    buildInputs = [
      libgbm
      libglvnd
      libinput
      libxkbcommon
      linux-pam
      seatd
      udev
      wayland
    ];

    # These are loaded with dlopen(), which only finds them through the binary's
    # rpath. Linking them explicitly puts them there.
    env.RUSTFLAGS = toString (
      map (arg: "-C link-arg=" + arg) [
        "-Wl,--push-state,--no-as-needed"
        "-lEGL"
        "-lwayland-client"
        "-lwayland-egl"
        "-lxkbcommon"
        "-Wl,--pop-state"
      ]
    );
  };

  # Everything in Cargo.lock, compiled. It only builds again when that, a
  # Cargo.toml or something above changes, and not with our own code.
  cargoArtifacts = craneLib.buildDepsOnly (
    common
    // {
      # Without what only the checks need.
      buildPhaseCargoCommand = "cargoWithProfile build --locked";
      doCheck = false;
    }
  );

  # The same for the checks, which are not part of the package: `nix flake check`
  # runs them, and a program that fails them can still be built and tried.
  checked = common // {
    cargoArtifacts = craneLib.buildDepsOnly (common // { pname = "defenestrate-checks"; });
  };
  checks = {
    clippy = craneLib.cargoClippy (
      checked // { cargoClippyExtraArgs = "--workspace --all-targets -- -D warnings"; }
    );

    # tests/headless.rs draws with Mesa's software renderer, which the sandbox does not
    # have by default. What we rely on of other programs has small tests of its own: dbus has
    # the bus, ffmpeg makes the tapes, and xwayland-satellite brings Xwayland. util-linux has
    # unshare, for a test that mounts a disk. pinentry-gnome3 asks the keyring's prompter, as
    # GnuPG has it do, and shows that the secret exchange is the same as gcr's. systemd has
    # journalctl, and what makes a journal for it to read.
    tests = craneLib.cargoTest (
      checked
      // {
        cargoTestExtraArgs = "--workspace";
        nativeCheckInputs = [
          dbus
          ffmpeg-headless
          pinentry-gnome3
          systemd
          util-linux
          xwayland-satellite
        ];
        preCheck = ''
          export HOME=$TMPDIR XDG_RUNTIME_DIR=$TMPDIR
          export LIBGL_ALWAYS_SOFTWARE=1
          export LIBGL_DRIVERS_PATH=${mesa}/lib/dri
          export GBM_BACKENDS_PATH=${mesa}/lib/gbm
          export __EGL_VENDOR_LIBRARY_FILENAMES=${mesa}/share/glvnd/egl_vendor.d/50_mesa.json
          export FONTCONFIG_FILE=${makeFontsConf { fontDirectories = [ dejavu_fonts ]; }}
          export DEFENESTRATE_REQUIRE_HEADLESS=1
        '';
      }
    );
  };
in
craneLib.buildPackage (
  common
  // {
    inherit cargoArtifacts;
    nativeBuildInputs = common.nativeBuildInputs ++ [ makeWrapper ];

    doCheck = false;

    # foot is the terminal of last resort, after $TERMINAL and Alacritty.
    # xdg-utils opens files from the cabinet, dbus carries notifications, and
    # ffmpeg makes the camcorder's tapes. xwayland-satellite runs apps that need
    # X11, and brings Xwayland.
    postFixup = ''
      wrapProgram $out/bin/defenestrate --suffix PATH : ${
        lib.makeBinPath [
          dbus
          ffmpeg-headless
          foot
          xdg-utils
          xwayland-satellite
        ]
      }
    '';

    passthru = {
      rustflags = common.env.RUSTFLAGS;
      inherit checks;
    };

    meta = {
      description = "A toy desktop you walk around in: directories are rooms, apps are windows on the wall";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
      mainProgram = "defenestrate";
    };
  }
)
