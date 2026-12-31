//! Works on files as root while the app shows a folder as administrator. Started by `pkexec`, after polkit
//! asked for an administrator's password, and only ever by the app: there is nothing here for people to run.
//!
//! # Threat model
//!
//! Who can write any file as root can become root: a new file in `/etc/cron.d` is enough. So whoever can give
//! this helper a job is root, and the closed list of jobs does not change that. It only keeps mistakes small.
//! What protects the computer is who can give it one:
//!
//! - *The password, every time.* The policy says `auth_admin` and never `auth_admin_keep`: with that, polkit
//!   would let every program of the same session start a helper of its own for some minutes, without asking.
//! - *A private line.* Jobs come on the connection that the app made for this process, and from nowhere else: no
//!   socket with a name, nothing on D-Bus, no file. It is a pair of sockets and not a pipe, because the ends of a
//!   pipe can be opened by every program of the same user through `/proc/<app>/fd`, and sockets can not. The helper
//!   serves as many jobs as come, so one password is enough for a visit, and it ends with the line, or after five
//!   minutes without a job.
//!
//! Who is trusted: root, the kernel, polkit, and the app that the person with the password started it from. A
//! program that already controls that app (a debugger, for example, where the system lets one attach to it)
//! controls this as well, just as it could wait for the password itself.
//!
//! Who is not trusted: every other user, every other program, and the contents of any folder that
//! somebody other than root can write to.
//!
//! What could go wrong, and what stops it:
//!
//! - *Swapped folders and links.* While we work in someone's folder, they can replace a part of the path
//!   by a link to `/etc`. So no path is ever used twice: `walk` opens it one name at a time, never through
//!   a link, unless only root can have made that link. After that everything happens relative to the open
//!   folder, and every step into a tree is an `openat` that refuses links.
//! - *Hard links.* A second name for someone else's file in a user's folder must not get that file a new
//!   owner. Files with several names there are left alone unless they belong to the folder's owner.
//! - *Programs that run as root for everybody.* Set-user-id, set-group-id on files, and file capabilities are
//!   never created: not by copying, not by changing permissions, not by saving an edited file. What lands in
//!   a folder of root belongs to root and can not be changed by others.
//! - *Things that are not files.* Devices are never copied or opened. `/`, the system's own top folders,
//!   `/proc`, `/sys`, `/dev` and the stores of Nix and Guix are never deleted, moved or written to, and work
//!   stops at other drives mounted inside a folder.
//! - *Reading and writing for the user.* The user's side of `Read` and `Write` is opened with the user's
//!   own rights, so the kernel decides what they may reach. Those rights belong to a thread, and every job has
//!   its own, so jobs that run at the same time do not get in each other's way.
//! - *Half a file.* Contents go into a new file next to the old one, which then takes its place at once.
//! - *What is handed to us.* The environment, inherited files, the working folder and limits are reset
//!   before anything else. Jobs come on stdin, so they do not show up in the list of processes, and their
//!   length is limited. No program is started, ever.

#![deny(unsafe_op_in_unsafe_fn)]

mod walk;
mod work;

use obsidra_core::mark;
use obsidra_core::admin::{Event, Hello, IDLE, Job, PROTOCOL, Reply, Say, What};
use obsidra_core::ops::{Answer, Choice, Control, Progress};
use std::collections::HashMap;
use std::io::{BufRead, IsTerminal, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// A job names files; one with a hundred thousand of them still fits.
const LONGEST: u64 = 64 << 20;

/// More than anybody starts by hand, and few enough for the limit on open files.
const MOST: usize = 32;

/// Time to remove what is unfinished, but never a process that stays behind.
const PATIENCE: Duration = Duration::from_secs(20);

/// The user this is done for.
#[derive(Clone, Copy)]
pub struct User {
    pub uid: u32,
    pub gid: u32,
}

/// Leaves nothing of what the caller set up, and finds out who that is.
fn settle_in() -> Result<User, &'static str> {
    // The app hands us a socket. With a terminal, a person or a script is trying things out.
    if std::io::stdin().is_terminal() {
        return Err(mark!("Obsidra starts this program when it needs it."));
    }
    // SAFETY: no other thread is running yet; plain system calls with values, or with structs that live
    // until the call returns.
    unsafe {
        libc::close_range(3, libc::c_uint::MAX, 0);
        libc::umask(0o077);
        let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        let mut files: libc::rlimit = std::mem::zeroed();
        libc::getrlimit(libc::RLIMIT_NOFILE, &mut files);
        files.rlim_cur = files.rlim_max.min(8192);
        libc::setrlimit(libc::RLIMIT_NOFILE, &files);
        let all = libc::rlimit { rlim_cur: libc::RLIM_INFINITY, rlim_max: libc::RLIM_INFINITY };
        libc::setrlimit(libc::RLIMIT_FSIZE, &all);
    }
    let uid = std::env::var("PKEXEC_UID").ok().and_then(|u| u.parse::<u32>().ok());
    for (name, _) in std::env::vars_os().collect::<Vec<_>>() {
        // SAFETY: still the only thread.
        unsafe { std::env::remove_var(name) };
    }
    // SAFETY: as above.
    unsafe { std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin") };
    std::env::set_current_dir("/").map_err(|_| mark!("The root folder can not be entered."))?;
    // SAFETY: always succeeds.
    let me = unsafe { libc::geteuid() };
    // Tests run it as themselves. A released helper is root or nothing.
    if cfg!(debug_assertions) && me != 0 {
        // SAFETY: always succeeds.
        return Ok(User { uid: me, gid: unsafe { libc::getegid() } });
    }
    let uid = uid.filter(|_| me == 0).ok_or(mark!("Obsidra starts this program when it needs it."))?;
    // SAFETY: the struct and the buffer it points into live until the number is copied out.
    let gid = unsafe {
        let mut buffer = vec![0 as libc::c_char; 16 << 10];
        let (mut entry, mut found) = (std::mem::zeroed::<libc::passwd>(), std::ptr::null_mut());
        libc::getpwuid_r(uid, &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found);
        if found.is_null() { None } else { Some(entry.pw_gid) }
    };
    Ok(User { uid, gid: gid.ok_or(mark!("The user who asked is not known here."))? })
}

static OUT: Mutex<()> = Mutex::new(());

/// False when nobody listens any more.
fn tell(job: u64, event: Event) -> bool {
    let _one = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let mut line = serde_json::to_vec(&Reply { job, event }).expect("events are plain data");
    line.push(b'\n');
    let mut out = std::io::stdout().lock();
    out.write_all(&line).and_then(|()| out.flush()).is_ok()
}

fn read_line(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut line = vec![];
    let n = input.take(LONGEST).read_until(b'\n', &mut line).ok()?;
    (n > 0 && line.ends_with(b"\n")).then_some(line)
}

/// Seconds that also pass while the computer sleeps: a lid that was closed for an hour must not keep the rights.
fn now() -> Duration {
    // SAFETY: a zeroed timespec is valid, and the call only fills it.
    unsafe {
        let mut at: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut at);
        Duration::new(at.tv_sec as u64, at.tv_nsec as u32)
    }
}

struct Running {
    ctl: Control,
    /// Gone when no more answers will come, which counts as "cancel".
    answers: Option<Sender<Choice>>,
    told: Progress,
}

struct Jobs {
    running: HashMap<u64, Running>,
    /// When the last one ended.
    quiet: Duration,
}

type Shared = Arc<Mutex<Jobs>>;

fn lock(jobs: &Shared) -> MutexGuard<'_, Jobs> {
    jobs.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reports on what runs, and ends the process when nothing has for a while.
fn watch(jobs: Shared, idle: Duration) {
    loop {
        std::thread::sleep(Duration::from_millis(100).min(idle));
        let mut all = lock(&jobs);
        // Under the lock: a job that comes at this moment was not begun, and the app knows from that.
        if all.running.is_empty() && now().saturating_sub(all.quiet) >= idle {
            std::process::exit(0);
        }
        let mut heard = true;
        for (id, job) in &mut all.running {
            let progress = job.ctl.progress();
            if progress != job.told {
                heard &= tell(*id, Event::Progress(progress.clone()));
                job.told = progress;
            }
        }
        if !heard {
            stop(&mut all);
        }
    }
}

fn stop(all: &mut Jobs) {
    for job in all.running.values_mut() {
        job.ctl.cancel();
        job.answers = None;
    }
}

/// Every job has a thread of its own, started from the main one: it borrows the user's rights and gives up
/// root's further groups, and both end with the thread.
fn begin(jobs: &Shared, id: u64, job: Job, user: User) {
    let (ctl, (tx, rx)) = (Control::default(), channel());
    {
        let mut all = lock(jobs);
        if all.running.len() >= MOST {
            tell(id, Event::Refused(mark!("Too many things are being done as administrator at once. Try again when some are finished.").into()));
            return;
        }
        all.running.insert(id, Running { ctl: ctl.clone(), answers: Some(tx), told: Progress::default() });
        tell(id, Event::Begun);
    }
    let jobs = jobs.clone();
    std::thread::spawn(move || {
        let last = catch_unwind(AssertUnwindSafe(|| work(id, job, &user, &ctl, rx)));
        let mut all = lock(&jobs);
        all.running.remove(&id);
        all.quiet = now();
        drop(all);
        tell(id, last.unwrap_or_else(|_| Event::Refused(mark!("The administrator helper stopped before it was done. Check the files before you try again.").into())));
    });
}

fn work(id: u64, job: Job, user: &User, ctl: &Control, answers: Receiver<Choice>) -> Event {
    let ask = |conflict: &obsidra_core::ops::Conflict| {
        tell(id, Event::Ask(Box::new(conflict.clone())));
        answers.recv().unwrap_or(Choice { answer: Answer::Cancel, for_all: false })
    };
    work::run(job, user, ctl, &ask, &|event| _ = tell(id, event))
}

fn main() {
    // Only tests are in a hurry. Read before the environment is emptied.
    let idle = std::env::var("OBSIDRA_ADMIN_IDLE_MS").ok().filter(|_| cfg!(debug_assertions)).and_then(|t| t.parse().ok()).map_or(IDLE, Duration::from_millis);
    let user = match settle_in() {
        Ok(user) => user,
        Err(why) => {
            eprintln!("obsidra-admin: {why}");
            std::process::exit(2);
        }
    };
    let jobs: Shared = Arc::new(Mutex::new(Jobs { running: HashMap::new(), quiet: now() }));
    let watched = jobs.clone();
    std::thread::spawn(move || watch(watched, idle));

    let mut input = std::io::stdin().lock();
    if !read_line(&mut input).and_then(|l| serde_json::from_slice::<Hello>(&l).ok()).is_some_and(|h| h.obsidra == PROTOCOL) {
        tell(0, Event::Refused(mark!("The app and its administrator helper are of different versions. Close all windows of Obsidra and start it again. If that does not help, install it again.").into()));
        std::process::exit(2);
    }
    tell(0, Event::Ready);
    // Anything that is not understood ends it, like the end of the input.
    while let Some(Ok(Say { job: id, what })) = read_line(&mut input).map(|l| serde_json::from_slice(&l)) {
        if let What::Do(job) = what {
            if lock(&jobs).running.contains_key(&id) {
                break;
            }
            begin(&jobs, id, *job, user);
            continue;
        }
        // One that is over by now needs nothing any more.
        if let Some(job) = lock(&jobs).running.get_mut(&id) {
            match what {
                What::Pause(on) => job.ctl.pause(on),
                What::Answer(choice) => _ = job.answers.as_ref().map(|a| a.send(choice)),
                What::Cancel => {
                    job.ctl.cancel();
                    job.answers = None;
                }
                What::Do(_) => unreachable!("begun above"),
            }
        }
    }
    let end = now() + PATIENCE;
    stop(&mut lock(&jobs));
    while !lock(&jobs).running.is_empty() {
        if now() > end {
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::process::exit(0);
}
