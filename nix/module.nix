# `programs.defenestrate`: installs it and lists it on the login screen. It takes
# what builds our packages from a nixpkgs, so that the program comes from that of
# the system and suits its graphics drivers.
mkPackages:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.defenestrate;
  inherit (config.services.xserver) xkb;

  arguments = [
    "--agent"
    (if cfg.polkitAgent == null then "none" else cfg.polkitAgent)
    "--prompter"
    (if cfg.keyringPrompter == null then "none" else cfg.keyringPrompter)
  ]
  ++ cfg.extraArgs;

  # What the login screen runs. A shell would be left if it did not `exec`.
  login = pkgs.writeShellScript "defenestrate-login" ''
    # A login manager may pass on what an earlier desktop told systemd.
    unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY
    # The system's keyboard, except for what you chose yourself. A variant only
    # means something with its layout.
    if [ ! -v XKB_DEFAULT_LAYOUT ]; then
      export XKB_DEFAULT_LAYOUT=${lib.escapeShellArg xkb.layout}
      export XKB_DEFAULT_VARIANT=${lib.escapeShellArg xkb.variant}
    fi
    [ -v XKB_DEFAULT_MODEL ] || export XKB_DEFAULT_MODEL=${lib.escapeShellArg xkb.model}
    [ -v XKB_DEFAULT_OPTIONS ] || export XKB_DEFAULT_OPTIONS=${lib.escapeShellArg xkb.options}
    [ -v XKB_CONFIG_ROOT ] || export XKB_CONFIG_ROOT=${lib.escapeShellArg "${xkb.dir}"}
    exec ${lib.getExe cfg.package} --session --login-screen ${lib.escapeShellArgs arguments}
  '';

  # The second name keeps the wrapper that NixOS puts around sessions, with SDDM
  # among others, from starting graphical-session.target for us. The services of
  # other desktops hang on that. The program sets its own name for apps, and runs
  # the one service that needs the target, the portal, by itself.
  entry = pkgs.writeTextFile {
    name = "defenestrate-session";
    destination = "/share/wayland-sessions/defenestrate.desktop";
    text = ''
      [Desktop Entry]
      Type=Application
      Name=Defenestrate
      Comment=A toy desktop you walk around in
      DesktopNames=Defenestrate;X-NIXOS-SYSTEMD-AWARE
      Exec=${login}
    '';
    derivationArgs.passthru.providedSessions = [ "defenestrate" ];
  };
in
{
  options.programs.defenestrate = {
    enable = lib.mkEnableOption null // {
      description = ''
        Whether to install Defenestrate, a toy desktop you walk around in, and to
        list it on the login screen.

        Its lock opens for your password, which PAM checks. Whoever is at the
        computer can still get to another terminal with Ctrl+Alt+F1 to F12, so log
        out on those. An account without a password cannot open the lock at all.
      '';
    };

    package = lib.mkOption {
      type = lib.types.package;
      default = (mkPackages pkgs).defenestrate;
      defaultText = lib.literalMD "Defenestrate, built with the system's nixpkgs";
      description = "The Defenestrate package to use.";
    };

    polkitAgent = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = "own";
      example = lib.literalExpression "lib.getExe pkgs.soteria";
      description = ''
        Who asks for your password when polkit wants it, such as to set the computer's
        time from the clock on the wall. With `"own"` you sign a slip inside the world.
        Anything else is the command of another agent, which runs for as long as the
        session, with its arguments separated by spaces. With `null` there is none, and
        whatever takes a password fails.
      '';
    };

    keyringPrompter = lib.mkOption {
      type = lib.types.nullOr (lib.types.enum [ "own" ]);
      default = "own";
      description = ''
        Who asks for the passwords of GNOME Keyring, of SSH keys in gcr's agent and of GnuPG
        with pinentry-gnome3. With `"own"` Pam asks for them on a slip inside the world, and
        refuses any other program that asks. With `null` it is left to gcr-prompter, if that
        is installed.
      '';
    };

    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [
        "--scale"
        "DP-1=2"
        "--sleep-after"
        "never"
      ];
      description = ''
        More arguments for Defenestrate when it is started from the login screen.
        `defenestrate --help` lists them. If it does not start, the reason is in
        {file}`~/.local/state/defenestrate/session.log`.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];
    # Last, as the first may be what an automatic login starts.
    services.displayManager.sessionPackages = lib.mkAfter [ entry ];
    hardware.graphics.enable = lib.mkDefault true;
    # What the lock asks. It only knows what to do with a password.
    security.pam.services.defenestrate.fprintAuth = false;
    # logind asks it who may switch terminals.
    security.polkit.enable = lib.mkDefault true;
    # Apps ask these for a file picker, among others.
    xdg.portal = {
      enable = lib.mkDefault true;
      extraPortals = [ pkgs.xdg-desktop-portal-gtk ];
      # Only in here. Other desktops keep what they have.
      config.defenestrate = {
        default = lib.mkDefault [ "gtk" ];
        "org.freedesktop.impl.portal.Secret" = lib.mkDefault [ "gnome-keyring" ];
      };
    };
  };
}
