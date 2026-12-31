# Working as administrator on NixOS, in a virtual machine: the module brings polkit to the helper, one password is good
# for one helper, and for nobody else.
{ self, pkgs }:

let
  # What the app does, without its windows: starts the helper on a pair of sockets and types the password for it.
  visit = pkgs.writers.writePython3Bin "visit" { libraries = [ pkgs.python3Packages.pexpect ]; doCheck = false; } ''
    import json, os, pathlib, pexpect, pexpect.fdpexpect, pty, socket, sys

    policy = pathlib.Path("/run/current-system/sw/share/polkit-1/actions/io.github.maremon7415.Obsidra.policy").read_text()
    helper = policy.split("exec.path\">")[1].split("<")[0]

    def start(password):
        ours, theirs = socket.socketpair()
        # pkexec asks on the terminal of the process, and this makes one.
        pid, terminal = pty.fork()
        if pid == 0:
            print("terminal:", os.ttyname(2), "session:", os.environ.get("XDG_SESSION_ID"), file=sys.stderr)
            os.dup2(theirs.fileno(), 0)
            os.dup2(theirs.fileno(), 1)
            os.execv("/run/wrappers/bin/pkexec", ["pkexec", helper])
        child = pexpect.fdpexpect.fdspawn(terminal, encoding="utf-8", timeout=30)
        theirs.close()
        lines = ours.makefile("rw")
        say(lines, {"obsidra": 2})
        found = child.expect(["Password: ", pexpect.EOF])
        assert found == 0, f"no question, but: {child.before} {os.waitpid(pid, 0)}"
        if password is None:
            return child, lines
        child.sendline(password)
        assert json.loads(lines.readline())["event"] == "Ready"
        return child, lines

    def say(lines, what):
        lines.write(json.dumps(what) + "\n")
        lines.flush()

    def do(lines, number, job):
        say(lines, {"job": number, "what": {"Do": job}})
        while True:
            event = json.loads(lines.readline())["event"]
            print(event, flush=True)
            if isinstance(event, dict) and ("Done" in event or "Refused" in event):
                return event

    _, lines = start("secret")
    made = do(lines, 1, {"Do": {"NewFile": {"path": "/etc/made-by-obsidra", "contents": list(b"hello")}}})
    assert not made["Done"]["failed"], made
    # A second job needs no second password.
    assert "Done" in do(lines, 2, {"List": "/root"})
    # The store is not to be touched, and says what to do instead.
    store = str(pathlib.Path("/etc/static").resolve())
    refused = do(lines, 3, {"Do": {"Delete": [store]}})
    assert "configuration" in json.dumps(refused), refused
    # Links in /etc lead there, and reading through them works.
    assert "Done" in do(lines, 4, {"List": "/etc/static"})
    # With the first one still there, another program has to ask again.
    start(None)
    print("ALL GOOD", flush=True)
  '';
in pkgs.testers.runNixOSTest {
  name = "obsidra-admin";
  nodes.machine = {
    imports = [ self.nixosModules.default ];
    programs.obsidra.enable = true;
    environment.systemPackages = [ visit ];
    users.users.alice = { isNormalUser = true; extraGroups = [ "wheel" ]; password = "secret"; };
    # On a real terminal: only the session in front of the screen may ask.
    services.getty.autologinUser = "alice";
  };
  testScript = ''
    machine.wait_for_unit("multi-user.target")
    machine.wait_until_succeeds("loginctl list-sessions | grep alice")
    machine.succeed("obsidra --version")
    # From outside of a session there is no way in, whoever asks.
    helper = machine.succeed("sed -n 's/.*exec.path\">\\(.*\\)<.*/\\1/p' /run/current-system/sw/share/polkit-1/actions/io.github.maremon7415.Obsidra.policy").strip()
    machine.succeed(f"test -x {helper}")
    said = machine.fail(f"su alice -c 'echo | /run/wrappers/bin/pkexec {helper}' 2>&1")
    assert "Not authorized" in said, said
    machine.sleep(2)
    machine.send_chars("visit > /tmp/said 2>&1; touch /tmp/over\n")
    machine.wait_for_file("/tmp/over", timeout=120)
    print(machine.succeed("cat /tmp/said"))
    machine.succeed("grep 'ALL GOOD' /tmp/said")
    assert machine.succeed("stat -c '%U %a' /etc/made-by-obsidra").strip() == "root 644"
    # All of them ended with the program that started them.
    machine.wait_until_fails("pgrep obsidra-admin", timeout=10)
  '';
}
