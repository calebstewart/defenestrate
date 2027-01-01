# The session on a virtual computer: a screen, a keyboard and a mouse of its own.
# `nix build .#session-test` leaves pictures of its screen in result/. Its devices
# cannot sleep, and its graphics card does not survive an attempt, so waking up is
# for a real computer. It can be turned off, which comes last.
{
  testers,
  defenestrate,
  strace,
}:
testers.runNixOSTest {
  name = "defenestrate-session";
  # Mesa's software renderer draws, and needs the cores.
  nodes.machine =
    { pkgs, ... }:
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
      users.users.alice = {
        isNormalUser = true;
        password = "alice";
      };
      services.getty.autologinUser = "alice";
      fonts.packages = [ pkgs.dejavu_fonts ];
      environment.systemPackages = [
        defenestrate
        pkgs.foot
        pkgs.xterm
        strace
      ];
      programs.bash.loginShellInit = ''
        # For the test to say what to run on the terminal.
        if [ "$(tty)" = /dev/tty1 ]; then
          while true; do
            until [ -e /home/alice/go ]; do sleep 0.2; done
            args=$(cat /home/alice/go)
            rm -f /home/alice/go
            defenestrate --session --no-sound $args
            echo $? > /home/alice/ended
          done
        fi
      '';
    };

  testScript = ''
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

    with subtest("It quits by itself"):
        start("--quit-after 5s --scale 1.25")
        said("scale 1.25")
        ended(0)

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
        machine.succeed("systemctl suspend")
        said("the computer: Sleeping")
        said("the computer: Woken { slept: false }", within=20)
        machine.sleep(1)
        machine.screenshot("16-not-suspended")
        for key in ["x", "ret"]:
            machine.send_key(key)
        machine.sleep(3)

    machine.copy_from_machine("/home/alice/.local/state/defenestrate", "")

    with subtest("The button turns the computer off"):
        machine.screenshot("17-up-again")
        click()
        click()
        machine.wait_for_shutdown()
  '';
}
