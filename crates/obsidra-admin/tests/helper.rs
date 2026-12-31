//! The helper as the app sees it: a process that is told things on stdin. It runs as whoever runs the
//! tests, which only debug builds allow. Every job here stays inside a scratch folder; what the helper
//! refuses to touch elsewhere is tested in `work.rs`, by asking the guard without running a job.

use obsidra_core::admin::{Event, Hello, Job, PROTOCOL, Reply, Say, What};
use obsidra_core::ops::info::{Change, Rule};
use obsidra_core::ops::{Answer, Choice, Report, Request};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_obsidra-admin"));
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    command
}

/// One helper, past the greeting.
struct Helper {
    child: Child,
    say: Option<ChildStdin>,
    out: BufReader<ChildStdout>,
}

impl Helper {
    fn new(mut command: Command) -> Self {
        let mut child = command.spawn().unwrap();
        let (say, out) = (child.stdin.take(), BufReader::new(child.stdout.take().unwrap()));
        let mut helper = Helper { child, say, out };
        helper.write(&Hello { obsidra: PROTOCOL });
        assert!(matches!(helper.hear(), Some((0, Event::Ready))));
        helper
    }

    fn write(&mut self, what: &impl serde::Serialize) {
        writeln!(self.say.as_mut().unwrap(), "{}", serde_json::to_string(what).unwrap()).unwrap();
    }

    fn say(&mut self, job: u64, what: What) {
        self.write(&Say { job, what });
    }

    fn give(&mut self, id: u64, job: &Job) {
        self.say(id, What::Do(Box::new(job.clone())));
    }

    /// None at its end.
    fn hear(&mut self) -> Option<(u64, Event)> {
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        let reply: Reply = serde_json::from_str(Some(line).filter(|l| !l.is_empty())?.as_str()).unwrap();
        Some((reply.job, reply.event))
    }

    /// Everything about one job up to its end, with `answer` for every question.
    fn follow(&mut self, id: u64, answer: Answer) -> Vec<Event> {
        let mut all = vec![];
        loop {
            let (job, event) = self.hear().expect("it stopped too early");
            assert_eq!(job, id);
            if let Event::Ask(_) = event {
                self.say(id, What::Answer(Choice { answer, for_all: false }));
            }
            let last = matches!(event, Event::Done(_) | Event::Refused(_));
            all.push(event);
            if last {
                return all;
            }
        }
    }

    /// Hangs up and waits for its end.
    fn end(mut self) -> ExitStatus {
        self.say.take();
        while self.hear().is_some() {}
        self.child.wait().unwrap()
    }
}

/// Everything a helper of its own said about one job.
fn talk(job: &Job, answer: Answer) -> Vec<Event> {
    let mut helper = Helper::new(command());
    helper.give(1, job);
    let all = helper.follow(1, answer);
    assert!(helper.end().success());
    all
}

fn done(job: Job, answer: Answer) -> Report {
    match talk(&job, answer).pop() {
        Some(Event::Done(report)) => report,
        other => panic!("{other:?}"),
    }
}

fn good(job: Job) -> Report {
    let r = done(job, Answer::Cancel);
    assert!(r.failed.is_empty() && !r.cancelled, "{r:?}");
    r
}

fn refused(job: Job) -> String {
    match talk(&job, Answer::Cancel).pop() {
        Some(Event::Refused(why)) => why,
        Some(Event::Done(mut r)) if r.made.is_empty() && !r.failed.is_empty() => r.failed.remove(0).why,
        other => panic!("{other:?}"),
    }
}

/// Whether set-user-id can be given here at all: the sandbox of a service may forbid it to everybody.
fn can_mark(file: &Path) -> bool {
    match fs::set_permissions(file, PermissionsExt::from_mode(0o6755)) {
        Err(e) if e.raw_os_error() == Some(1) => {
            eprintln!("left out: this system lets nobody give set-user-id");
            false
        }
        r => r.is_ok() || panic!("{r:?}"),
    }
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn put(path: &Path, text: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    path.into()
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn mode(path: impl AsRef<Path>) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

fn copy(from: &Path, to: &Path) -> Job {
    Job::Do(Request::Copy { sources: vec![from.into()], to: to.into() })
}

fn moved(from: &Path, to: &Path) -> Job {
    Job::Do(Request::Move { sources: vec![from.into()], to: to.into() })
}

#[test]
fn everyday_work() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    put(&p("a/one"), "1");
    put(&p("a/sub/two"), "22");
    symlink("one", p("a/link")).unwrap();
    fs::create_dir(p("b")).unwrap();

    let rows: Vec<_> = talk(&Job::List(p("a")), Answer::Cancel).into_iter().filter_map(|e| if let Event::Rows(r) = e { Some(r) } else { None }).flatten().collect();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| *r.dir == *p("a")));

    let r = good(copy(&p("a"), &p("b")));
    assert_eq!((r.made, read(p("b/a/sub/two")), fs::read_link(p("b/a/link")).unwrap()), (vec![p("b/a")], "22".into(), "one".into()));
    good(Job::Undo(r.undo.unwrap()));
    assert!(!p("b/a").exists() && p("a/one").exists());

    let r = good(moved(&p("a"), &p("b")));
    assert!(!p("a").exists() && p("b/a/one").exists());
    let r = good(Job::Undo(r.undo.unwrap()));
    assert!(p("a/one").exists() && !p("b/a").exists());
    good(Job::Undo(r.undo.unwrap()));
    assert!(p("b/a/one").exists());

    let r = good(Job::Do(Request::Rename(vec![(p("b/a/one"), p("b/a/three"))])));
    good(Job::Undo(r.undo.unwrap()));
    assert!(p("b/a/one").exists());
    good(Job::Do(Request::NewFolder(p("new"))));
    good(Job::Do(Request::NewFile { path: p("new/file"), contents: b"x".to_vec() }));
    assert_eq!((mode(p("new")), mode(p("new/file"))), (0o755, 0o644));
    good(Job::Do(Request::Duplicate(vec![p("new/file")])));
    assert_eq!(fs::read_dir(p("new")).unwrap().count(), 2);
    good(Job::Do(Request::Delete(vec![p("new"), p("b")])));
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
}

#[test]
fn moving_to_another_drive() {
    let (t, far) = (dir(), tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap());
    if fs::metadata(t.path()).unwrap().dev() == fs::metadata(far.path()).unwrap().dev() {
        return;
    }
    let one = put(&t.path().join("a/one"), "1");
    fs::set_permissions(&one, PermissionsExt::from_mode(0o640)).unwrap();
    let r = good(moved(&t.path().join("a"), far.path()));
    assert!(!t.path().join("a").exists());
    assert_eq!((read(far.path().join("a/one")), mode(far.path().join("a/one"))), ("1".into(), 0o640));
    good(Job::Undo(r.undo.unwrap()));
    assert_eq!((read(&one), fs::read_dir(far.path()).unwrap().count()), ("1".into(), 0));
}

#[test]
fn questions() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    put(&p("a/f"), "new");
    put(&p("a/g"), "g");
    put(&p("b/a/f"), "old");
    put(&p("b/a/keep"), "k");
    assert!(done(copy(&p("a"), &p("b")), Answer::Cancel).cancelled);
    assert_eq!(done(copy(&p("a"), &p("b")), Answer::Skip).skipped, 1);
    assert_eq!(read(p("b/a/f")), "old");
    let r = done(copy(&p("a"), &p("b")), Answer::KeepBoth);
    assert_eq!(r.made, [p("b/a (2)")]);
    let r = done(copy(&p("a/f"), &p("b/a")), Answer::Replace);
    assert!(r.undo.is_none(), "what was there is gone");
    assert_eq!(read(p("b/a/f")), "new");
    let r = done(copy(&p("a"), &p("b")), Answer::Replace);
    assert!(r.failed.is_empty() && !p("b/a/keep").exists());
    assert_eq!(fs::read_dir(p("b")).unwrap().count(), 2, "nothing unfinished is left");

    // Merging asks again for the files inside, and `talk` can only give one answer.
    fs::remove_file(p("b/a/f")).unwrap();
    fs::remove_file(p("b/a/g")).unwrap();
    put(&p("b/a/keep"), "k");
    let r = done(moved(&p("a"), &p("b")), Answer::Merge);
    assert!(r.failed.is_empty() && !p("a").exists());
    assert_eq!((read(p("b/a/f")), read(p("b/a/keep"))), ("new".into(), "k".into()));
    let r = good(Job::Undo(r.undo.unwrap()));
    assert!(p("a/f").exists() && p("b/a/keep").exists() && !p("b/a/f").exists());
    assert!(r.undo.is_some());
    assert!(refused(copy(&p("a"), &p("a"))).contains("inside itself"));
}

#[test]
fn editing_a_file() {
    let t = dir();
    let file = put(&t.path().join("etc/conf"), "old");
    fs::set_permissions(&file, PermissionsExt::from_mode(0o640)).unwrap();
    let mine = t.path().join("mine");
    let read_job = |copy: &Path| Job::Read { file: file.clone(), copy: copy.into() };
    let stamp = |events: Vec<Event>| events.into_iter().find_map(|e| if let Event::Stamp(s) = e { Some(s) } else { None });
    let seen = stamp(talk(&read_job(&mine), Answer::Cancel)).unwrap();
    assert_eq!((read(&mine), mode(&mine)), ("old".into(), 0o600));
    refused(read_job(&mine));
    fs::write(&mine, "new and longer").unwrap();
    let write = |seen| Job::Write { copy: mine.clone(), file: file.clone(), seen };
    let next = stamp(talk(&write(seen), Answer::Cancel)).unwrap();
    assert_eq!((read(&file), mode(&file)), ("new and longer".into(), 0o640));
    assert!(refused(write(seen)).contains("changed by someone else"));
    if can_mark(&file) {
        fs::set_permissions(&file, PermissionsExt::from_mode(0o4755)).unwrap();
        assert!(refused(write(next)).contains("rights of its owner"));
    }
    fs::set_permissions(&file, PermissionsExt::from_mode(0o644)).unwrap();
    fs::hard_link(&file, t.path().join("etc/other")).unwrap();
    assert!(refused(write(next)).contains("hard links"));
    assert_eq!(fs::read_dir(t.path().join("etc")).unwrap().count(), 2, "nothing unfinished is left");
}

#[test]
fn links_in_open_folders_are_not_followed() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    let secret = put(&p("secret/file"), "s");
    symlink(p("secret"), p("way")).unwrap();
    symlink(&secret, p("link")).unwrap();
    for job in [
        copy(&secret, &p("way")),
        copy(&p("way/file"), t.path()),
        Job::List(p("way")),
        Job::Read { file: p("link"), copy: p("x") },
        Job::Read { file: p("way/file"), copy: p("x") },
        Job::Do(Request::NewFile { path: p("way/new"), contents: vec![] }),
        Job::Do(Request::Delete(vec![p("way/file")])),
        Job::Change { paths: vec![p("link")], what: Change { rule: Rule { set: 0o777, ..Rule::default() }, ..Change::default() } },
    ] {
        let why = refused(job);
        assert!(why.contains("link"), "{why}");
    }
    assert_eq!((read(&secret), fs::read_dir(p("secret")).unwrap().count()), ("s".into(), 1));
    // Deleting a link, or a folder with one, takes only the link.
    put(&p("d/x"), "");
    symlink(p("secret"), p("d/in")).unwrap();
    good(Job::Do(Request::Delete(vec![p("way"), p("d")])));
    assert!(secret.exists() && !p("d").exists());
    // And changing permissions of what is inside goes past links.
    fs::create_dir(p("e")).unwrap();
    symlink(&secret, p("e/in")).unwrap();
    let all = Rule { set: 0o777, ..Rule::default() };
    good(Job::Change { paths: vec![p("e")], what: Change { rule: all, inside: Some((all, all)), ..Change::default() } });
    assert_ne!(mode(&secret), 0o777);
}

/// Someone exchanges a folder for a link as fast as they can while the helper works in it.
#[test]
fn a_race_is_lost_by_the_attacker() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    put(&p("target/precious"), "p");
    put(&p("play/dir/precious"), "bait");
    symlink(p("target"), p("play/trap")).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let (a, b, end) = (p("play/dir"), p("play/trap"), stop.clone());
    let attacker = std::thread::spawn(move || {
        use std::os::unix::ffi::OsStrExt;
        let (a, b) = (std::ffi::CString::new(a.as_os_str().as_bytes()).unwrap(), std::ffi::CString::new(b.as_os_str().as_bytes()).unwrap());
        while !end.load(Relaxed) {
            // SAFETY: both are NUL-terminated.
            unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) };
        }
    });
    let mut worked = 0;
    for i in 0..60 {
        let open = Rule { set: 0o777, ..Rule::default() };
        let job = match i % 4 {
            0 => Job::Do(Request::NewFile { path: p("play/dir/new"), contents: vec![] }),
            1 => Job::Do(Request::Delete(vec![p("play/dir/precious")])),
            2 => Job::Change { paths: vec![p("play")], what: Change { rule: open, inside: Some((open, open)), ..Change::default() } },
            _ => copy(&p("play"), t.path()),
        };
        if let Some(Event::Done(r)) = talk(&job, Answer::Skip).pop() {
            worked += r.failed.is_empty() as u32;
        }
        assert_eq!(fs::read_dir(p("target")).unwrap().count(), 1);
        assert_eq!(read(p("target/precious")), "p");
        assert_ne!(mode(p("target/precious")), 0o777);
    }
    stop.store(true, Relaxed);
    attacker.join().unwrap();
    assert!(worked > 0, "the race was never even close");
}

#[test]
fn refusals() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    let file = put(&p("f"), "x");
    fs::create_dir(p("to")).unwrap();
    for job in [Request::Trash(vec![file.clone()]), Request::Link { sources: vec![file.clone()], to: p("to") }, Request::HardLink { sources: vec![file.clone()], to: p("to") }] {
        assert!(refused(Job::Do(job)).contains("can not be done as administrator"));
    }
    refused(Job::Do(Request::Rename(vec![(file.clone(), p("to/elsewhere"))])));
    let socket = std::os::unix::net::UnixListener::bind(p("socket")).unwrap();
    assert!(refused(copy(&p("socket"), &p("to"))).contains("socket"));
    drop(socket);

    // Set-user-id is neither made nor copied, and goes when anything else changes.
    let rule = |set| Change { rule: Rule { set, ..Rule::default() }, ..Change::default() };
    assert!(refused(Job::Change { paths: vec![file.clone()], what: rule(0o4000) }).contains("rights of their owner"));
    if !can_mark(&file) {
        return;
    }
    good(copy(&file, &p("to")));
    assert_eq!(mode(p("to/f")), 0o755);
    let r = good(Job::Change { paths: vec![file.clone()], what: rule(0o020) });
    assert_eq!(mode(&file), 0o775);
    good(Job::Undo(r.undo.unwrap()));
    assert_eq!(mode(&file), 0o755);
    good(Job::Change { paths: vec![p("to")], what: rule(0o2000) });
    assert_eq!(mode(p("to")) & 0o2000, 0o2000, "for folders it only means the group is passed on");
}

/// What it says to a first line, and how it ends.
fn greet(line: &str) -> (Option<i32>, String) {
    let mut child = command().spawn().unwrap();
    writeln!(child.stdin.take().unwrap(), "{line}").unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn nonsense_and_other_versions() {
    let job = serde_json::to_string(&Job::List("/".into())).unwrap();
    for line in ["", "{}", "{\"obsidra\":1}", "{\"obsidra\":99}", "{\"obsidra\":2,\"run\":\"/bin/true\"}", &job] {
        let (code, said) = greet(line);
        assert!(code == Some(2) && said.contains("different versions") && !said.contains("Ready"), "{line}: {said}");
    }
    for line in ["", "{}", "\"List\"", "{\"job\":1,\"what\":{\"Do\":{\"Run\":\"/bin/true\"}}}", "{\"job\":1,\"what\":{\"Do\":{\"Do\":{\"Copy\":{}}}}}"] {
        let mut helper = Helper::new(command());
        writeln!(helper.say.as_mut().unwrap(), "{line}").unwrap();
        assert!(helper.hear().is_none(), "{line}");
        assert!(helper.child.wait().unwrap().success());
    }
}

#[test]
fn a_whole_visit() {
    let t = dir();
    let p = |n: &str| t.path().join(n);
    put(&p("a/f"), "new");
    put(&p("b/f"), "old");
    let mut helper = Helper::new(command());
    // One waits for an answer while others come and go.
    helper.give(1, &copy(&p("a/f"), &p("b")));
    while !matches!(helper.hear().unwrap(), (1, Event::Ask(_))) {}
    helper.give(2, &Job::List(p("a")));
    assert!(helper.follow(2, Answer::Cancel).iter().any(|e| matches!(e, Event::Rows(r) if r.len() == 1)));
    helper.give(3, &Job::Do(Request::Delete(vec![p("missing")])));
    assert!(matches!(helper.follow(3, Answer::Cancel).pop(), Some(Event::Done(r)) if r.failed.len() == 1));
    helper.give(4, &Job::Do(Request::NewFolder(p("c"))));
    let Some(Event::Done(made)) = helper.follow(4, Answer::Cancel).pop() else { panic!() };
    // For one that is over, or never was.
    helper.say(4, What::Cancel);
    helper.say(77, What::Pause(true));
    helper.give(5, &Job::Undo(made.undo.unwrap()));
    assert!(matches!(helper.follow(5, Answer::Cancel).pop(), Some(Event::Done(r)) if r.failed.is_empty()));
    assert!(!p("c").exists());
    helper.say(1, What::Answer(Choice { answer: Answer::Replace, for_all: false }));
    assert!(matches!(helper.follow(1, Answer::Cancel).pop(), Some(Event::Done(r)) if r.made == [p("b/f")]));
    assert_eq!(read(p("b/f")), "new");

    // Stopping one job is not the end.
    put(&p("b/f"), "old");
    helper.give(6, &copy(&p("a/f"), &p("b")));
    while !matches!(helper.hear().unwrap(), (6, Event::Ask(_))) {}
    helper.say(6, What::Cancel);
    assert!(matches!(helper.follow(6, Answer::Replace).pop(), Some(Event::Done(r)) if r.cancelled));
    assert_eq!(read(p("b/f")), "old");
    helper.give(7, &Job::List(p("a")));
    helper.follow(7, Answer::Cancel);
    assert!(helper.end().success());
}

#[test]
fn it_does_not_stay_behind() {
    // After a while without a job, however long the last one took.
    let t = dir();
    put(&t.path().join("a/f"), "");
    put(&t.path().join("b/f"), "");
    let mut quick = command();
    quick.env("OBSIDRA_ADMIN_IDLE_MS", "400");
    let mut helper = Helper::new(quick);
    helper.give(1, &copy(&t.path().join("a/f"), &t.path().join("b")));
    while !matches!(helper.hear().unwrap(), (1, Event::Ask(_))) {}
    std::thread::sleep(std::time::Duration::from_millis(900));
    helper.say(1, What::Answer(Choice { answer: Answer::Skip, for_all: false }));
    helper.follow(1, Answer::Skip);
    assert!(helper.hear().is_none(), "it ends by itself");
    assert!(helper.child.wait().unwrap().success());

    // With the app, and it cleans up what it was making.
    let from = t.path().join("from");
    fs::create_dir(&from).unwrap();
    for i in 0..20_000 {
        fs::write(from.join(i.to_string()), "x").unwrap();
    }
    fs::create_dir(t.path().join("to")).unwrap();
    let mut helper = Helper::new(command());
    helper.give(1, &copy(&from, &t.path().join("to")));
    while !matches!(helper.hear().unwrap(), (1, Event::Progress(_))) {}
    assert!(helper.end().success());
    assert_eq!(fs::read_dir(t.path().join("to")).unwrap().count(), 0);
}

#[test]
fn a_clean_start() {
    let t = dir();
    let mut there = command();
    there.current_dir(t.path()).env("OBSIDRA_TEST", "1");
    let helper = Helper::new(there);
    let of = |what: &str| PathBuf::from(format!("/proc/{}/{what}", helper.child.id()));
    assert_eq!(fs::read_link(of("cwd")).unwrap(), Path::new("/"));
    assert!(read(of("status")).contains("Umask:\t0077"));
    assert!(helper.end().success());
}

#[test]
fn not_for_a_terminal() {
    // SAFETY: plain calls that make a new terminal; the descriptor is ours alone.
    let terminal = unsafe {
        let main = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(main >= 0 && libc::grantpt(main) == 0 && libc::unlockpt(main) == 0);
        let name = std::ffi::CStr::from_ptr(libc::ptsname(main)).to_str().unwrap().to_owned();
        fs::File::open(name).unwrap()
    };
    let out = command().stdin(terminal).stderr(Stdio::piped()).output().unwrap();
    assert!(out.status.code() == Some(2) && out.stdout.is_empty());
}

/// The helper as real root with a real user: runs again in a namespace with ids of its own, where root is
/// only root over the scratch folder. Skipped where the system does not allow that.
#[test]
fn as_root_for_a_user() {
    const ME: &str = "as_root_for_a_user";
    if std::env::var_os("OBSIDRA_AS_ROOT").is_none() {
        let out = Command::new("unshare").args(["--map-auto", "--map-root-user"]).arg(std::env::current_exe().unwrap()).args(["--exact", ME, "--nocapture"]).env("OBSIDRA_AS_ROOT", "1").output();
        let Ok(out) = out else { return };
        let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert!(!text.contains("running 1 test") || out.status.success(), "{text}");
        return;
    }
    // Someone who exists here, because the helper looks up the group.
    let passwd = read("/etc/passwd");
    let Some((uid, gid)) = passwd.lines().filter_map(|l| { let mut p = l.split(':').skip(2); Some((p.next()?.parse::<u32>().ok()?, p.next()?.parse::<u32>().ok()?)) }).find(|(u, _)| (1000..60000).contains(u)) else { return };
    // SAFETY: the helper reads it from its environment; this test runs alone in its process.
    unsafe { std::env::set_var("PKEXEC_UID", uid.to_string()) };
    let t = dir();
    let p = |n: &str| t.path().join(n);
    fs::set_permissions(t.path(), PermissionsExt::from_mode(0o755)).unwrap();
    let give = |n: &str| std::os::unix::fs::lchown(p(n), Some(uid), Some(gid)).unwrap();
    let who = |n: &str| { let m = fs::symlink_metadata(p(n)).unwrap(); (m.uid(), m.gid()) };
    fs::create_dir(p("sys")).unwrap();
    fs::create_dir(p("home")).unwrap();
    for d in ["sys", "home"] {
        fs::set_permissions(p(d), PermissionsExt::from_mode(0o755)).unwrap();
    }
    give("home");
    put(&p("sys/conf"), "root's");
    fs::set_permissions(p("sys/conf"), PermissionsExt::from_mode(0o600)).unwrap();

    // Reading and writing back happens with the rights of the user on their side.
    let ask = |job: &Job| talk(job, Answer::Cancel);
    let seen = ask(&Job::Read { file: p("sys/conf"), copy: p("home/copy") }).into_iter().find_map(|e| if let Event::Stamp(s) = e { Some(s) } else { None }).unwrap();
    assert_eq!((who("home/copy"), read(p("home/copy"))), ((uid, gid), "root's".into()));
    refused(Job::Read { file: p("sys/conf"), copy: p("sys/copy") });
    assert!(!p("sys/copy").exists(), "the user can not write there");
    put(&p("sys/private"), "secret");
    fs::set_permissions(p("sys/private"), PermissionsExt::from_mode(0o600)).unwrap();
    refused(Job::Write { copy: p("sys/private"), file: p("sys/conf"), seen });
    assert_eq!(read(p("sys/conf")), "root's", "the user can not read that copy");
    fs::write(p("home/copy"), "edited").unwrap();
    good(Job::Write { copy: p("home/copy"), file: p("sys/conf"), seen });
    assert_eq!((who("sys/conf"), mode(p("sys/conf")), read(p("sys/conf"))), ((0, 0), 0o600, "edited".into()));

    // What lands in a folder belongs to its owner, and nobody else can write to what is root's.
    good(copy(&p("sys/conf"), &p("home")));
    assert_eq!(who("home/conf"), (uid, gid));
    put(&p("home/tool"), "x");
    give("home/tool");
    fs::set_permissions(p("home/tool"), PermissionsExt::from_mode(0o4777)).unwrap();
    let r = good(moved(&p("home/tool"), &p("sys")));
    assert_eq!((who("sys/tool"), mode(p("sys/tool"))), ((0, 0), 0o755));
    good(Job::Undo(r.undo.unwrap()));
    assert_eq!((who("home/tool"), mode(p("home/tool"))), ((uid, gid), 0o777), "back with its owner, without set-user-id");
    good(Job::Do(Request::NewFolder(p("home/new"))));
    assert_eq!(who("home/new"), (uid, gid));

    // A second name for root's file must not get it a new owner.
    fs::hard_link(p("sys/private"), p("home/mine")).unwrap();
    let take = Change { uid: Some(uid), ..Change::default() };
    assert!(refused(Job::Change { paths: vec![p("home/mine")], what: take }).contains("hard link"));
    assert_eq!(who("sys/private"), (0, 0));
    let r = good(Job::Change { paths: vec![p("sys/conf")], what: take });
    assert_eq!(who("sys/conf").0, uid);
    good(Job::Undo(r.undo.unwrap()));
    assert_eq!(who("sys/conf").0, 0);

    // All of that in one process: what one job gives up, the next one still has.
    let mut helper = Helper::new(command());
    for (id, copy) in [(1, "home/first"), (2, "home/second")] {
        helper.give(id, &Job::Read { file: p("sys/conf"), copy: p(copy) });
        assert!(matches!(helper.follow(id, Answer::Cancel).pop(), Some(Event::Done(_))));
        assert_eq!(who(copy), (uid, gid));
    }
    helper.give(3, &Job::Do(Request::NewFile { path: p("sys/new"), contents: vec![] }));
    helper.follow(3, Answer::Cancel);
    assert_eq!(who("sys/new"), (0, 0));
    assert!(helper.end().success());

    // Links only count where nobody but root can make them. The store of Nix belongs to root and a group of builders.
    fs::create_dir(p("store")).unwrap();
    symlink(p("sys/conf"), p("store/roots")).unwrap();
    symlink(p("sys/conf"), p("store/built")).unwrap();
    give("store/built");
    fs::set_permissions(p("store"), PermissionsExt::from_mode(0o1775)).unwrap();
    good(Job::Read { file: p("store/roots"), copy: p("home/copy4") });
    assert!(refused(Job::Read { file: p("store/built"), copy: p("home/copy5") }).contains("link"));
    symlink("conf", p("sys/link")).unwrap();
    symlink(p("sys/conf"), p("home/link")).unwrap();
    good(Job::Read { file: p("sys/link"), copy: p("home/copy2") });
    assert!(refused(Job::Read { file: p("home/link"), copy: p("home/copy3") }).contains("link"));

    // Without pkexec's word on who asked, root's helper does nothing.
    let mut child = Command::new(env!("CARGO_BIN_EXE_obsidra-admin")).env_remove("PKEXEC_UID").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(2));
    println!("really ran");
}
