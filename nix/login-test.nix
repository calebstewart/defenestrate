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
      # An app that asks for a file, and writes down which it got.
      asks = pkgs.writers.writePython3Bin "asks" { libraries = [ pkgs.python3Packages.jeepney ]; } ''
        from jeepney import DBusAddress, HeaderFields, new_method_call
        from jeepney.io.blocking import open_dbus_connection

        portal = DBusAddress(
            "/org/freedesktop/portal/desktop",
            bus_name="org.freedesktop.portal.Desktop",
            interface="org.freedesktop.portal.FileChooser",
        )
        bus = open_dbus_connection(bus="SESSION")
        body = ("", "Which cake?", {})
        bus.send(new_method_call(portal, "OpenFile", "ssa{sv}", body))
        while True:
            message = bus.receive()
            if message.header.fields.get(HeaderFields.member) == "Response":
                break
        with open("/home/alice/answer", "w") as file:
            print(message.body, file=file)
      '';
    in
    {
      imports = [ module ];
      virtualisation = {
        cores = 8;
        memorySize = 4096;
        qemu.options = [
          "-vga none -device virtio-gpu-pci,xres=1280,yres=800 -device virtio-mouse-pci"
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
      systemd.user.targets.other-session = {
        bindsTo = [ "graphical-session.target" ];
      };
      # The login unlocks it.
      services.gnome.gnome-keyring.enable = true;
      users.users.alice = {
        isNormalUser = true;
        # Or systemd might forget everything before we can look.
        linger = true;
        password = "alice";
      };
      fonts.packages = [ pkgs.dejavu_fonts ];
      environment.systemPackages = [
        asks
        pkgs.foot
        pkgs.libsecret
      ];
    };

  testScript = ''
    LOG = "/home/alice/.local/state/defenestrate/session.log"

    def said(text):
        machine.wait_until_succeeds(f"grep -q '{text}' {LOG}", timeout=20)

    def alice(command):
        # Not in a session of its own, which could pass for another desktop.
        bus = "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus"
        return f"runuser -u alice -- env {bus} {command}"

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
        # greetd has one worker for the login screen, and starts another for you.
        # Reading the word "Password" off the screen can take two minutes.
        machine.wait_until_succeeds(
            "test $(pgrep -fc 'greetd.*--session-worker') -ge 2", timeout=10
        )
        machine.sleep(2)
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

    with subtest("The keyring is open"):
        machine.succeed("echo -n 1234 | " + alice("timeout 10 secret-tool store --label=Safe safe code"))
        code = machine.succeed(alice("timeout 10 secret-tool lookup safe code"))
        assert code == "1234", code

    with subtest("An app gets a file picker"):
        machine.succeed("echo yes > /home/alice/cake && chown alice /home/alice/cake")
        # Also after the portal crashed.
        machine.succeed("pkill -KILL -u alice -f 'xdg-desktop-portal --replace'")
        said("the portal ended")
        machine.sleep(2)
        machine.succeed(alice("systemd-run --user --unit asks asks"))
        machine.wait_until_succeeds("pgrep -u alice -f xdg-desktop-portal-gtk", timeout=10)
        machine.sleep(3)
        # Just beside the terminal on the wall, or E would pick that up. There is room
        # there, so the picker ends up where you look.
        for _ in range(4):
            machine.send_monitor_command("mouse_move 10 0")
        machine.sleep(1)
        # Out of the bag, onto the wall, and up to it.
        machine.send_key("e")
        machine.sleep(1)
        machine.send_key("e")
        machine.sleep(1)
        machine.send_monitor_command("mouse_button 1")
        machine.send_monitor_command("mouse_button 0")
        machine.sleep(2)
        machine.screenshot("2-picker")
        # This opens a field for the path, which loses what comes too soon.
        machine.send_chars("/")
        machine.sleep(1)
        machine.send_chars("home/alice/cake", delay=0.05)
        machine.sleep(1)
        machine.send_chars("\n")
        machine.sleep(1)
        machine.screenshot("2-picked")
        machine.wait_until_succeeds("grep -q file:///home/alice/cake /home/alice/answer", timeout=5)
        # The target stays off, and with it the lock of the other desktop.
        machine.fail(alice("systemctl --user is-active graphical-session.target"))
        machine.fail("test -e /home/alice/other-lock-began")

    def lock():
        session = "$(loginctl show-seat seat0 -p ActiveSession --value)"
        machine.succeed(f"loginctl lock-session {session}")
        said("the computer: Lock")
        machine.sleep(1)

    with subtest("Its lock takes the password you logged in with"):
        machine.fail(f"grep -q 'only pretends' {LOG}")
        lock()
        machine.send_chars("malice\n")
        machine.sleep(5)
        machine.screenshot("2-locked")
        machine.send_key("ctrl-alt-backspace")
        machine.sleep(1)
        machine.succeed("pgrep -u alice foot")
        machine.send_chars("alice\n")
        machine.sleep(5)
        machine.screenshot("2-unlocked")

    with subtest("Killed while it is locked, it leaves nobody in"):
        lock()
        # Only the session, not the process that clears up after it.
        machine.succeed("pkill -KILL -u alice -o defenestrate")
        login_screen("2-killed")
        log_in()
        said("showing 1280x800")
        machine.sleep(3)

    with subtest("Quitting ends at the login screen"):
        machine.send_key("ctrl-alt-backspace")
        said("the end")
        login_screen("3-quit")
        machine.fail(alice("systemctl --user show-environment") + " | grep Defenestrate")

    with subtest("So does a failed start, and the log says why"):
        machine.succeed("echo 'export XKB_DEFAULT_LAYOUT=nonsense' > /home/alice/.profile")
        log_in()
        said("loading the keyboard layout")
        login_screen("4-failed")

    with subtest("And it starts again after that, also where a desktop crashed"):
        machine.succeed("rm /home/alice/.profile")
        machine.succeed(alice("systemctl --user start other-session.target"))
        log_in()
        said("showing 1280x800")
        machine.sleep(2)
        machine.screenshot("5-again")
        said("stopping what an earlier desktop left behind")
        machine.fail(alice("systemctl --user is-active graphical-session.target"))

    machine.copy_from_machine("/home/alice/.local/state/defenestrate", "")
  '';
}
