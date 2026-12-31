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
      services.xserver.xkb = {
        layout = "de";
        variant = "neo";
      };
      system.stateVersion = "26.11";
    }).config;
  inherit (system.services) displayManager;
in
assert displayManager.defaultSession == null;
assert displayManager.sessionData.autologinSession == "other";
assert system.security.polkit.enable && system.hardware.graphics.enable;
assert lib.elem defenestrate system.environment.systemPackages;
runCommand "defenestrate-module" { } ''
  entries=${displayManager.sessionData.desktops}/share/wayland-sessions
  test -e $entries/other.desktop
  login=$(sed -n 's/^Exec=//p' $entries/defenestrate.desktop)

  # Run it, with something that tells instead of the program.
  sed 's|^ *exec [^ ]*|told|' $login > login
  told() {
    echo "''${WAYLAND_DISPLAY-none} $XKB_DEFAULT_LAYOUT ''${XKB_DEFAULT_VARIANT-none}"
    printf '<%s>' "$@"
  }
  try() { (. ./login); }
  args="<--session><--terminal><foot --title=it's>"
  test "$(WAYLAND_DISPLAY=wayland-1 try)" = "none de neo"$'\n'"$args"
  test "$(XKB_DEFAULT_LAYOUT=fr try)" = "none fr none"$'\n'"$args"
  touch $out
''
