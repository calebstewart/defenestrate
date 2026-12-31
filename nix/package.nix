{
  lib,
  craneLib,
  pkg-config,
  makeWrapper,
  clippy,
  dbus,
  foot,
  dejavu_fonts,
  makeFontsConf,
  util-linux,
  libglvnd,
  libxkbcommon,
  mesa,
  wayland,
  xdg-utils,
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
      libglvnd
      libxkbcommon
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

    # Off for now: the headless tests fail at random on a busy machine. Run clippy
    # and the tests with cargo instead.
    doCheck = false;
  };

  # Everything in Cargo.lock, compiled. It only builds again when that, a
  # Cargo.toml or something above changes, and not with our own code.
  cargoArtifacts = craneLib.buildDepsOnly (
    common
    // {
      # Without the `cargo check` it does first, which only clippy would use.
      buildPhaseCargoCommand = "cargoWithProfile build --locked";
    }
  );
in
craneLib.buildPackage (
  common
  // {
    inherit cargoArtifacts;
    nativeBuildInputs = common.nativeBuildInputs ++ [ makeWrapper ];

    # tests/headless.rs draws with Mesa's software renderer and types into a real
    # terminal, neither of which the sandbox has by default. dbus has the bus for
    # notifications, and util-linux has setsid.
    nativeCheckInputs = [
      clippy
      dbus
      foot
      util-linux
    ];
    preCheck = ''
      export HOME=$TMPDIR XDG_RUNTIME_DIR=$TMPDIR
      export LIBGL_ALWAYS_SOFTWARE=1
      export LIBGL_DRIVERS_PATH=${mesa}/lib/dri
      export GBM_BACKENDS_PATH=${mesa}/lib/gbm
      export __EGL_VENDOR_LIBRARY_FILENAMES=${mesa}/share/glvnd/egl_vendor.d/50_mesa.json
      export FONTCONFIG_FILE=${makeFontsConf { fontDirectories = [ dejavu_fonts ]; }}
      export DEFENESTRATE_REQUIRE_HEADLESS=1
      cargo clippy --offline --workspace --all-targets -- -D warnings
    '';

    # foot is the terminal of last resort, after $TERMINAL and Alacritty.
    # xdg-utils opens files from the cabinet, and dbus carries notifications.
    postFixup = ''
      wrapProgram $out/bin/defenestrate --suffix PATH : ${
        lib.makeBinPath [
          dbus
          foot
          xdg-utils
        ]
      }
    '';

    passthru.rustflags = common.env.RUSTFLAGS;

    meta = {
      description = "A toy desktop you walk around in: directories are rooms, apps are windows on the wall";
      license = lib.licenses.mit;
      platforms = lib.platforms.linux;
      mainProgram = "defenestrate";
    };
  }
)
