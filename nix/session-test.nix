# The session on a virtual computer: a screen, a keyboard and a mouse of its own.
# `nix build .#session-test` leaves pictures of its screen in result/. Its devices
# cannot sleep, and its graphics card does not survive an attempt, so waking up is
# for a real computer. It can be turned off, which comes last.
#
# This is also the only place besides login-test.nix where the lock meets PAM.
{
  testers,
  dbus,
  defenestrate,
  strace,
}:
testers.runNixOSTest {
  name = "defenestrate-session";
  # Mesa's software renderer draws, and needs the cores.
  nodes.machine =
    { lib, pkgs, ... }:
    {
      virtualisation = {
        cores = 8;
        memorySize = 4096;
        qemu.options = [
          "-vga none -device virtio-gpu-pci,id=gpu,max_outputs=2,xres=1280,yres=800 -device virtio-mouse-pci"
        ];
      };
      hardware.graphics.enable = true;
      # logind asks it who may switch terminals. Any desktop has it.
      security.polkit.enable = true;
      security.pam.services.defenestrate = { };
      # Whether it takes a password to set the time is up to the test.
      security.polkit.extraConfig = ''
        polkit.addRule(function(action, subject) {
          var time = action.id.indexOf("org.freedesktop.timedate1.") == 0;
          var network = action.id == "org.freedesktop.systemd1.manage-units"
            && action.lookup("unit") == "systemd-timesyncd.service";
          if (!time && !network) return;
          try {
            polkit.spawn(["${lib.getExe' pkgs.coreutils "test"}", "-e", "/run/anybody-sets-the-time"]);
            return polkit.Result.YES;
          } catch (error) {}
        });
      '';
      # It finds no servers, and is there to be stopped.
      services.timesyncd.enable = lib.mkForce true;
      users.users.alice = {
        isNormalUser = true;
        # polkit takes her password for that of an administrator.
        extraGroups = [ "wheel" ];
        # The test gives them another.
        password = "alice";
      };
      # A euro sign on AltGr+E.
      environment.sessionVariables.XKB_DEFAULT_LAYOUT = "de";
      services.getty.autologinUser = "alice";
      fonts.packages = [ pkgs.dejavu_fonts ];
      environment.systemPackages = [
        defenestrate
        dbus
        pkgs.foot
        pkgs.xterm
        strace
        pkgs.soteria
        # How far the time is from one that nobody can set.
        (pkgs.writers.writePython3Bin "time-offset" { } ''
          import time

          print(time.time() - time.clock_gettime(time.CLOCK_BOOTTIME))
        '')
        # Counts how often a process has something in its memory, in UTF-8.
        (pkgs.writers.writePython3Bin "find-in-memory" { } ''
          import re
          import sys

          pid, what = sys.argv[1], sys.argv[2].encode()
          count = 0
          with open(f"/proc/{pid}/maps") as maps, open(f"/proc/{pid}/mem", "rb") as mem:
              for line in maps:
                  start, end, kind = re.match(r"(\w+)-(\w+) (\S+)", line).groups()
                  if not kind.startswith("rw"):
                      continue
                  try:
                      mem.seek(int(start, 16))
                      part = mem.read(int(end, 16) - int(start, 16))
                      count += part.count(what)
                  except (OSError, ValueError):
                      pass
          print(count)
        '')
      ];
      programs.bash.loginShellInit = ''
        # For the test to say what to run on the terminal.
        if [ "$(tty)" = /dev/tty1 ]; then
          while true; do
            until [ -e /home/alice/go ]; do sleep 0.2; done
            args=$(cat /home/alice/go)
            rm -f /home/alice/go
            if [ -e /home/alice/env ]; then
              env $(cat /home/alice/env) defenestrate --session --no-sound $args
            else
              defenestrate --session --no-sound $args
            fi
            echo $? > /home/alice/ended
          done
        fi
      '';
    };

  testScript = ''
    import time

    LOG = "/home/alice/.local/state/defenestrate/session.log"

    def start(args=""):
        machine.succeed("rm -f /home/alice/ended")
        machine.succeed(f"echo '{args}' > /home/alice/new")
        machine.succeed("mv /home/alice/new /home/alice/go")

    def said(text, within=10):
        machine.wait_until_succeeds(f"grep -q '{text}' {LOG}", timeout=within)

    def ended(status, within=10):
        machine.wait_until_succeeds("test -e /home/alice/ended", timeout=within)
        assert machine.succeed("cat /home/alice/ended").strip() == str(status)
        # The keyboard and the screen are the terminal's again.
        machine.succeed("test $(cat /sys/class/tty/tty0/active) = tty1")

    def alice(command):
        # Not in a session of its own, which could pass for another desktop.
        bus = "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus"
        return f"runuser -u alice -- env {bus} {command}"

    def told():
        machine.succeed(
            alice("systemctl --user show-environment") + " | grep -q ^XDG_CURRENT_DESKTOP=Defenestrate"
        )

    def forgotten():
        # The broom may need a moment after a crash.
        machine.wait_until_fails(
            alice("systemctl --user show-environment")
            + " | grep -E '^(WAYLAND_DISPLAY|XDG_CURRENT_DESKTOP|XDG_SESSION_TYPE)='",
            timeout=5,
        )
        machine.wait_until_fails("pgrep -u alice defenestrate", timeout=5)

    def notify(text):
        machine.succeed(
            alice(
                "busctl --user call org.freedesktop.Notifications /org/freedesktop/Notifications"
                f" org.freedesktop.Notifications Notify 'susssasa{{sv}}i' Test 0 \"\" '{text}' \"\" 0 0 0"
            )
        )

    def plug(number, on):
        state = "on" if on else "off"
        machine.succeed(f"echo {state} > /sys/class/drm/card0-Virtual-{number}/status")
        # The kernel only tells by itself when a real plug moves.
        machine.succeed("udevadm trigger --action=change /sys/class/drm/card0")

    def second_screen(name):
        path = driver.out_dir / f"{name}.ppm"
        machine.send_monitor_command(f"screendump {path} gpu 1")

    machine.wait_for_unit("multi-user.target")
    machine.wait_until_succeeds("pgrep -u alice bash", timeout=10)
    # With a capital, and a character that takes AltGr. The module cannot set that.
    machine.succeed("echo 'alice:Wind0w€pane' | chpasswd")

    machine.sleep(1)
    with subtest("It shows a picture and takes input"):
        start()
        said("showing 1280x800")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        machine.sleep(3)
        machine.screenshot("1-start")
        machine.send_monitor_command("mouse_move 200 0")
        machine.sleep(1)
        machine.screenshot("2-looked-right")
        machine.send_key("tab")
        machine.sleep(2)
        machine.screenshot("3-bag")
        machine.send_key("esc")

    with subtest("The beeper is on the bus of the user"):
        told()
        notify("The cake is ready")
        machine.sleep(1)
        machine.screenshot("3-beeper")

    with subtest("Another terminal and back"):
        machine.send_key("ctrl-alt-f2")
        said("somebody else has the screens")
        machine.wait_until_succeeds("test $(cat /sys/class/tty/tty0/active) = tty2")
        machine.sleep(2)
        machine.screenshot("4-other-terminal")
        machine.send_key("ctrl-alt-f1")
        said("the screens are ours again")
        machine.sleep(2)
        machine.screenshot("5-back")
        machine.send_monitor_command("mouse_move -200 0")
        machine.sleep(1)
        machine.screenshot("6-looked-left")

    with subtest("An app that needs X11 opens"):
        machine.fail("pgrep -u alice Xwayland")
        machine.succeed("su alice -c 'DISPLAY=:0 xterm -T Old >/dev/null 2>&1 &'")
        machine.wait_until_succeeds("pgrep -u alice Xwayland", timeout=10)
        machine.sleep(3)
        machine.screenshot("6-xterm")
        machine.succeed("pkill -u alice xterm")
        machine.sleep(5)

    with subtest("Displays come and go"):
        plug(2, True)
        said("showing 1024x768.*on Virtual-2")
        machine.sleep(2)
        second_screen("7-second")
        machine.send_key("ctrl-alt-f2")
        machine.wait_until_succeeds("test $(cat /sys/class/tty/tty0/active) = tty2")
        machine.sleep(1)
        machine.send_key("ctrl-alt-f1")
        machine.wait_until_succeeds("test $(cat /sys/class/tty/tty0/active) = tty1")
        machine.sleep(2)
        machine.screenshot("8-both-back")
        second_screen("8-second-back")
        # The one you look through goes, and you look through the other.
        plug(1, False)
        said("you look through Virtual-2")
        machine.sleep(2)
        second_screen("9-only-second")
        plug(2, False)
        said("no display is left")
        plug(1, True)
        machine.sleep(3)
        machine.screenshot("10-first-again")

    with subtest("It quits at once"):
        machine.send_key("ctrl-alt-backspace")
        ended(0)
        said("the end")
        machine.sleep(1)
        machine.screenshot("11-quit")
        forgotten()

    with subtest("Killed, it leaves nothing behind either"):
        start()
        said("showing 1280x800")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        told()
        machine.succeed("pkill -KILL -u alice -o defenestrate")
        ended(137)
        forgotten()

    with subtest("Another program may have the notifications"):
        machine.succeed(
            alice(
                "systemd-run --user --unit rival"
                " dbus-test-tool echo --name=org.freedesktop.Notifications"
            )
        )
        machine.wait_until_succeeds(
            alice("busctl --user status org.freedesktop.Notifications"), timeout=10
        )
        start()
        said("dbus-test-tool has the notifications")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        machine.sleep(2)
        machine.screenshot("11-rival")
        told()
        machine.succeed(alice("systemctl --user stop rival"))
        machine.wait_until_succeeds(
            alice("busctl --user status org.freedesktop.Notifications") + " | grep -q defenestrate",
            timeout=5,
        )
        notify("Now it is ours")
        machine.sleep(1)
        machine.screenshot("11-took-over")
        machine.send_key("ctrl-alt-backspace")
        ended(0)

    with subtest("Another desktop keeps the bus"):
        machine.succeed(
            alice(
                "systemd-run --user --unit other"
                " --socket-property=ListenStream=/run/user/1000/other sleep 1000"
            )
        )
        machine.succeed(alice("systemctl --user set-environment WAYLAND_DISPLAY=other"))
        start()
        said("another desktop of yours has the bus")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        machine.sleep(2)
        machine.screenshot("11-other-desktop")
        machine.send_key("ctrl-alt-backspace")
        ended(0)
        machine.succeed(
            alice("systemctl --user show-environment") + " | grep -q ^WAYLAND_DISPLAY=other"
        )
        machine.succeed(alice("systemctl --user stop other.socket other.service"))
        machine.succeed(alice("systemctl --user unset-environment WAYLAND_DISPLAY"))

    def type_password(last="e"):
        for key in ["shift-w", "i", "n", "d", "0", "w", "alt_r-e", "p", "a", "n", last]:
            machine.send_key(key)
        machine.send_key("ret")

    def locked_by_logind():
        session = "$(loginctl show-seat seat0 -p ActiveSession --value)"
        machine.succeed(f"loginctl lock-session {session}")
        said("the computer: Lock")
        machine.sleep(1)

    def looks_at(name):
        """How bright the screen is on average, up to 255."""
        path = driver.out_dir / f"{name}.ppm"
        machine.send_monitor_command(f"screendump {path}")
        return brightness(path)

    def brightness(path):
        for _ in range(50):
            if path.exists() and path.stat().st_size > 100:
                break
            time.sleep(0.1)
        time.sleep(0.3)
        picture = path.read_bytes().split(b"\n", 3)[3]
        return sum(picture[::101]) / len(picture[::101])

    def remembers(what):
        """How often the running program has this in its memory."""
        return int(machine.succeed(f"find-in-memory $(pgrep -u alice -o defenestrate) '{what}'"))

    with subtest("Without a PAM service the lock pretends"):
        machine.succeed("mv /etc/pam.d/defenestrate /root/service")
        start("--no-terminal")
        said("the lock only pretends")
        said("showing 1280x800")
        machine.sleep(3)
        lit = looks_at("lock-0-inside")
        locked_by_logind()
        assert looks_at("lock-1-asleep") < 20 < lit
        machine.send_key("x")
        machine.sleep(1)
        machine.screenshot("lock-2-pretending")
        # So this still quits, too.
        machine.send_key("ctrl-alt-backspace")
        ended(0)
        machine.succeed("mv /root/service /etc/pam.d/defenestrate")

    with subtest("With one it takes the password"):
        # Whatever this says, no key may get into the log.
        machine.succeed("echo RUST_LOG=trace > /home/alice/env")
        start("--no-terminal")
        said("showing 1280x800")
        machine.sleep(3)
        machine.fail(f"grep -q 'only pretends' {LOG}")
        locked_by_logind()
        machine.send_key("shift")
        machine.sleep(1)
        machine.screenshot("lock-3-real")
        # Not with a wrong one, nor by quitting.
        type_password(last="x")
        machine.sleep(1)
        machine.screenshot("lock-4-trying")
        machine.sleep(5)
        machine.send_key("ctrl-alt-backspace")
        machine.sleep(1)
        machine.fail("test -e /home/alice/ended")
        assert looks_at("lock-5-wrong") < 60
        # Another terminal is there, and back here it is still locked.
        machine.send_key("ctrl-alt-f2")
        machine.wait_until_succeeds("test $(cat /sys/class/tty/tty0/active) = tty2")
        machine.send_key("ctrl-alt-f1")
        machine.wait_until_succeeds("test $(cat /sys/class/tty/tty0/active) = tty1")
        machine.sleep(3)
        assert looks_at("lock-6-back") < 60
        # A display that comes now shows nothing.
        plug(2, True)
        said("showing 1024x768.*on Virtual-2")
        machine.sleep(2)
        second_screen("lock-7-second")
        assert brightness(driver.out_dir / "lock-7-second.ppm") < 20
        plug(2, False)
        machine.sleep(1)
        # The clock may have gone, and the first key counts all the same.
        type_password()
        machine.sleep(5)
        assert looks_at("lock-8-in") > 60
        # Now it quits again.

    with subtest("And keeps nothing of it"):
        # To know that it finds what is there.
        assert remembers("/home/alice") > 0
        for part in ["Wind0w", "0w€pan", "w€pane"]:
            assert remembers(part) == 0, f"{part} is still in memory"
            machine.fail(f"grep -rq '{part}' /home/alice/.local/state")
            machine.fail(f"journalctl --no-pager | grep -v 'must fail' | grep -q '{part}'")
        machine.fail(f"grep -q 'Calling input filter' {LOG}")
        machine.succeed("rm /home/alice/env")
        machine.send_key("ctrl-alt-backspace")
        ended(0)

    with subtest("It quits by itself"):
        start("--quit-after 5s --scale 1.25")
        said("scale 1.25")
        ended(0)

    with subtest("But not while it is locked, as the terminal is open"):
        start("--no-terminal --quit-after 8s")
        said("showing 1280x800")
        # That may be from the log before. By now it listens to logind.
        machine.sleep(3)
        locked_by_logind()
        machine.sleep(10)
        machine.fail("test -e /home/alice/ended")
        type_password()
        ended(0)
        said("the time is up")

    with subtest("It waits until its terminal is on the screen"):
        machine.succeed("chvt 2")
        start("--quit-after 3s")
        said("waiting for the screens")
        machine.succeed("chvt 1")
        said("showing 1280x800")
        ended(0)

    with subtest("But not for good"):
        machine.succeed("chvt 2")
        start()
        said("this terminal is not the one on the screen")
        machine.succeed("chvt 1")
        ended(1)

    with subtest("It does not hang for good"):
        start()
        said("showing 1280x800")
        machine.sleep(3)
        machine.execute(
            "strace -p $(pgrep -u alice -o defenestrate) -o /dev/null"
            " -e inject=epoll_wait,epoll_pwait,epoll_pwait2:delay_enter=100000000"
            " >/dev/null 2>&1 &"
        )
        machine.wait_until_succeeds(f"grep -q 'nothing moved' {LOG}", timeout=30)
        # It holds on to the dead.
        machine.succeed("pkill -KILL strace")
        # 128 and SIGABRT. The core dump takes a moment.
        ended(134, within=20)
        machine.sleep(1)
        machine.screenshot("12-hung")
        forgotten()

    # From the entrance of the home room to the button. The pointer acceleration
    # makes about twice as much of these steps.
    def to_the_button():
        start("/home/alice")
        said("showing 1280x800")
        machine.wait_until_succeeds("pgrep -u alice foot", timeout=10)
        machine.sleep(3)
        for _ in range(4):
            for _ in range(20):
                machine.send_monitor_command("mouse_move 10 0")
            # Or it loses some.
            machine.sleep(1)
        machine.send_monitor_command("mouse_move 0 14")
        machine.sleep(1)

    def click():
        machine.send_monitor_command("mouse_button 1")
        machine.send_monitor_command("mouse_button 0")
        machine.sleep(1)

    def up_to_the_clock(args=""):
        """Up the ladder in an empty room, where the wall stops you."""
        machine.succeed("install -d -o alice /home/alice/empty")
        start(f"/home/alice/empty --no-terminal {args}")
        machine.sleep(2)
        said("showing 1280x800")
        machine.sleep(3)
        machine.send_monitor_command("sendkey w 3000")
        machine.sleep(4)
        for steps in (10, 10, 11):
            for _ in range(steps):
                machine.send_monitor_command("mouse_move 0 -10")
            # Or it loses some.
            machine.sleep(1)

    def offset():
        return float(machine.succeed("time-offset"))

    def moved_by(before, seconds):
        by = offset() - before
        assert abs(by - seconds) < 2, f"the time moved by {by} s"

    def to_the_plug():
        for _ in range(20):
            machine.send_monitor_command("mouse_move 6 -5")
        machine.sleep(1)

    with subtest("The clock on the wall sets the time"):
        machine.succeed("touch /run/anybody-sets-the-time")
        machine.succeed("systemctl is-active systemd-timesyncd")
        before = offset()
        up_to_the_clock()
        machine.screenshot("13-below-the-clock")
        click()
        machine.sleep(2)
        machine.screenshot("13-at-the-clock")
        to_the_plug()
        machine.screenshot("13-at-the-plug")
        click()
        said("did Sync(false)")
        said("lasts=false")
        machine.screenshot("13-unplugged")
        machine.fail("systemctl is-active systemd-timesyncd")
        machine.send_key("up")
        machine.send_key("ret")
        said("did Move(1h)")
        machine.sleep(1)
        machine.screenshot("13-an-hour-later")
        moved_by(before, 3600)

    with subtest("But not without leave"):
        machine.succeed("rm /run/anybody-sets-the-time")
        before = offset()
        machine.send_key("down")
        machine.send_key("ret")
        said("no Move(1h ago), NobodyAsks")
        machine.screenshot("13-nobody-asks")
        moved_by(before, 0)
        machine.send_key("ctrl-alt-backspace")
        ended(0)

    with subtest("An agent asks for a password, and that may take as long as it does"):
        up_to_the_clock("--agent soteria")
        click()
        machine.sleep(2)
        before = offset()
        machine.send_key("down")
        machine.send_key("ret")
        machine.sleep(10)
        machine.screenshot("13-asked")
        machine.send_key("g")
        machine.sleep(1)
        machine.screenshot("13-raised")
        type_password()
        said("did Move(1h ago)")
        machine.sleep(1)
        machine.screenshot("13-an-hour-earlier")
        moved_by(before, -3600)
        machine.send_key("ctrl-alt-backspace")
        ended(0)
        machine.wait_until_fails("pgrep -u alice soteria", timeout=5)

    with subtest("A program keeps the computer on"):
        machine.succeed(
            "systemd-inhibit --what=shutdown --who=Cook --why='A cake is in the oven'"
            " sleep 1000 >/dev/null 2>&1 &"
        )
        machine.wait_until_succeeds("systemd-inhibit --list | grep -q Cook", timeout=10)
        to_the_button()
        machine.screenshot("13-at-the-button")
        click()
        said("May(Off, No(.*Cook: A cake is in the oven")
        machine.screenshot("14-cover")
        click()
        machine.screenshot("15-the-cake")
        machine.succeed("pgrep -u alice foot")
        machine.succeed("pkill -f '^sleep 1000'")

    with subtest("It goes dark before a suspend, and says if there was none"):
        # Stops every program for 5 seconds, and leaves the devices alone.
        machine.succeed("echo freezer > /sys/power/pm_test")
        plug(2, True)
        said("showing 1024x768.*on Virtual-2")
        machine.sleep(2)
        second_screen("16-second-before")
        machine.succeed("systemctl suspend")
        # Nobody can ask the computer anything now, only look at it.
        time.sleep(2)
        assert looks_at("16-frozen") < 20
        second_screen("16-second-frozen")
        assert brightness(driver.out_dir / "16-second-frozen.ppm") < 20
        said("the computer: Sleeping")
        said("the computer: Woken { slept: false }", within=20)
        machine.sleep(1)
        machine.screenshot("16-not-suspended")
        type_password()
        machine.sleep(5)

    machine.copy_from_machine("/home/alice/.local/state/defenestrate", "")

    with subtest("The button turns the computer off"):
        machine.screenshot("17-up-again")
        click()
        click()
        machine.wait_for_shutdown()
  '';
}
