# Logging in from a login screen on a virtual computer, with another desktop that
# starts by itself after a boot. `nix build .#login-test` leaves pictures of its
# screen in result/.
{
  testers,
  defenestrate,
  module,
}:
testers.runNixOSTest {
  name = "defenestrate-login";
  # To read the login screen, which takes its time.
  enableOCR = true;
  nodes.machine =
    { lib, pkgs, ... }:
    let
      # The other desktop: it only waits until you leave it.
      other = pkgs.writeShellScript "other-desktop" ''
        touch ~/other-began
        until [ -e ~/other-leave ]; do sleep 0.2; done
      '';
      otherEntry = pkgs.writeTextFile {
        name = "other-session";
        destination = "/share/wayland-sessions/other.desktop";
        text = ''
          [Desktop Entry]
          Name=Other
          Exec=${other}
        '';
        derivationArgs.passthru.providedSessions = [ "other" ];
      };
    in
    {
      imports = [ module ];
      virtualisation = {
        cores = 8;
        memorySize = 4096;
        qemu.options = [
          "-vga none -device virtio-gpu-pci,xres=1280,yres=800"
        ];
      };
      programs.defenestrate = {
        enable = true;
        package = defenestrate;
        extraArgs = [ "--no-sound" ];
      };
      services.displayManager = {
        regreet.enable = true;
        sessionPackages = [ otherEntry ];
      };
      services.greetd.settings.initial_session = {
        command = "${other}";
        user = "alice";
      };
      # ReGreet lists sessions in any order, and begins with the one you used last.
      systemd.tmpfiles.settings."20-last"."/var/lib/regreet/state.toml".C = {
        user = "greeter";
        group = "greeter";
        mode = "0644";
        argument = "${pkgs.writeText "state.toml" ''
          last_user = "alice"
          [user_to_last_sess]
          alice = "Defenestrate"
        ''}";
      };
      # Something of the other desktop, which has no business in ours.
      systemd.user.services.other-lock = {
        wantedBy = [ "graphical-session.target" ];
        serviceConfig.Type = "oneshot";
        script = "touch /home/alice/other-lock-began";
      };
      users.users.alice = {
        isNormalUser = true;
        password = "alice";
      };
      fonts.packages = [ pkgs.dejavu_fonts ];
      environment.systemPackages = [ pkgs.foot ];
    };

  testScript = ''
    LOG = "/home/alice/.local/state/defenestrate/session.log"

    def said(text):
        machine.wait_until_succeeds(f"grep -q '{text}' {LOG}", timeout=20)

    def login_screen(name):
        machine.wait_until_succeeds("pgrep -u greeter regreet", timeout=60)
        # Nothing of ours is left, and no shell either.
        machine.wait_until_fails("pgrep -u alice -f 'defenestrate|other-desktop'", timeout=10)
        machine.fail("loginctl list-sessions --no-legend | grep alice | grep seat0")
        machine.wait_for_text("Welcome back", timeout=60)
        machine.screenshot(name)

    def log_in():
        # Out of the way, so that what we read is new.
        machine.execute(f"mv {LOG} {LOG}.$(date +%s)")
        # The Login button, and then the password once it asks.
        machine.send_key("ret")
        machine.wait_for_text("Password", timeout=30)
        machine.send_chars("alice\n")

    with subtest("The other desktop still starts after a boot"):
        machine.wait_for_file("/home/alice/other-began", timeout=120)
        machine.fail(f"test -e {LOG}")
        machine.succeed("touch /home/alice/other-leave")
        login_screen("1-login")

    with subtest("Picked, it starts"):
        log_in()
        said("showing 1280x800")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        machine.sleep(3)
        machine.screenshot("2-started")
        machine.fail("test -e /home/alice/other-lock-began")

    with subtest("Quitting ends at the login screen"):
        machine.send_key("ctrl-alt-backspace")
        said("the end")
        login_screen("3-quit")

    with subtest("So does a failed start, and the log says why"):
        machine.succeed("echo 'export XKB_DEFAULT_LAYOUT=nonsense' > /home/alice/.profile")
        log_in()
        said("loading the keyboard layout")
        login_screen("4-failed")

    with subtest("And it starts again after that"):
        machine.succeed("rm /home/alice/.profile")
        log_in()
        said("showing 1280x800")
        machine.sleep(2)
        machine.screenshot("5-again")

    machine.copy_from_machine("/home/alice/.local/state/defenestrate", "")
  '';
}
