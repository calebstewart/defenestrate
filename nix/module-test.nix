# What the module makes of a system that has another desktop already.
{
  lib,
  pkgs,
  runCommand,
  defenestrate,
  module,
}:
let
  # Listed after ours, so that the order is not just that of the modules.
  other = pkgs.writeTextFile {
    name = "other-session";
    destination = "/share/wayland-sessions/other.desktop";
    text = ''
      [Desktop Entry]
      Name=Other
      Exec=other
    '';
    derivationArgs.passthru.providedSessions = [ "other" ];
  };
  system =
    (pkgs.nixos {
      imports = [
        module
        { services.displayManager.sessionPackages = [ other ]; }
      ];
      programs.defenestrate = {
        enable = true;
        package = defenestrate;
        extraArgs = [
          "--terminal"
          "foot --title=it's"
        ];
      };
      services.greetd.enable = true;
      services.fprintd.enable = true;
      services.xserver.xkb = {
        layout = "de";
        variant = "neo";
        options = "caps:escape";
        dir = "/keyboards";
      };
      system.stateVersion = "26.11";
    }).config;
  inherit (system.services) displayManager;
in
assert displayManager.defaultSession == null;
assert displayManager.sessionData.autologinSession == "other";
# Even where fingerprints are for everything else.
assert !system.security.pam.services.defenestrate.fprintAuth;
assert system.environment.etc ? "pam.d/defenestrate";
assert system.security.polkit.enable && system.hardware.graphics.enable;
assert system.xdg.portal.enable;
assert lib.elem pkgs.xdg-desktop-portal-gtk system.xdg.portal.extraPortals;
# Which keyring you have is up to you, as is what other desktops use.
assert !system.services.gnome.gnome-keyring.enable;
assert lib.attrNames system.xdg.portal.config == [ "defenestrate" ];
assert lib.elem defenestrate system.environment.systemPackages;
runCommand "defenestrate-module" { } ''
  entries=${displayManager.sessionData.desktops}/share/wayland-sessions
  test -e $entries/other.desktop
  login=$(sed -n 's/^Exec=//p' $entries/defenestrate.desktop)

  # Or NixOS starts the services of other desktops for us.
  grep -q '^DesktopNames=.*;X-NIXOS-SYSTEMD-AWARE$' $entries/defenestrate.desktop
  grep -q '|X-NIXOS-SYSTEMD-AWARE)' ${displayManager.sessionData.wrapper}

  # Run it, with something that tells instead of the program.
  sed 's|^ *exec [^ ]*|told|' $login > login
  told() {
    echo "''${WAYLAND_DISPLAY-none} $XKB_DEFAULT_LAYOUT ''${XKB_DEFAULT_VARIANT-none}" \
      "$XKB_DEFAULT_OPTIONS $XKB_CONFIG_ROOT"
    printf '<%s>' "$@"
  }
  try() { (. ./login); }
  args="<--session><--login-screen><--agent><${lib.getExe pkgs.soteria}><--terminal><foot --title=it's>"
  test "$(WAYLAND_DISPLAY=wayland-1 try)" = "none de neo caps:escape /keyboards"$'\n'"$args"
  test "$(XKB_DEFAULT_LAYOUT=fr try)" = "none fr none caps:escape /keyboards"$'\n'"$args"
  test "$(XKB_DEFAULT_OPTIONS=compose:ralt try)" = "none de neo compose:ralt /keyboards"$'\n'"$args"
  touch $out
''
