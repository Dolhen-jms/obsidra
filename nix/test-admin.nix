# Working as administrator on NixOS, in a virtual machine: the module brings polkit to the helper, one password is good
# for one helper, and for nobody else.
{ self, pkgs }:

let
  # What the app does, without its windows: starts the helper on a pair of sockets and types the password for it.
  visit = pkgs.writers.writePython3Bin "visit" { libraries = [ pkgs.python3Packages.pexpect ]; doCheck = false; } ''
    import json, os, pathlib, pexpect, socket, subprocess, time

    policy = pathlib.Path("/run/current-system/sw/share/polkit-1/actions/io.github.maremon7415.Obsidra.policy").read_text()
    helper = policy.split("exec.path\">")[1].split("<")[0]
    # In the place of the desktop's password dialog.
    agent = pexpect.spawn("pkttyagent", ["--process", str(os.getpid())], encoding="utf-8", timeout=30)
    time.sleep(2)

    def start(password):
        ours, theirs = socket.socketpair()
        subprocess.Popen(["/run/wrappers/bin/pkexec", "--disable-internal-agent", helper], stdin=theirs, stdout=theirs)
        theirs.close()
        lines = ours.makefile("rw")
        say(lines, {"obsidra": 2})
        agent.expect("Password: ")
        if password is None:
            return lines
        agent.sendline(password)
        assert json.loads(lines.readline())["event"] == "Ready"
        return lines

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

    lines = start("secret")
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
    # With the first one still there, a second one has to ask again.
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
    machine.wait_until_succeeds("test -e /tmp/over")
    print(machine.succeed("cat /tmp/said"))
    machine.succeed("grep 'ALL GOOD' /tmp/said")
    assert machine.succeed("stat -c '%U %a' /etc/made-by-obsidra").strip() == "root 644"
    # All of them ended with the program that started them.
    machine.wait_until_fails("pgrep -x obsidra-admin")
  '';
}
