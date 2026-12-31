//! Asks the helper that runs as root (`obsidra-admin`) to do what the user may not.

use obsidra_core::{lang::tr, t};
use super::Ask;
use crate::pane::Pane;
use crate::window::Window;
use adw::prelude::*;
use gtk::{gio, glib};
use obsidra_core::admin::{Event, Hello, Job, LONGEST, PROTOCOL, Reply, Say, Stamp, What};
use obsidra_core::ops::{Control, Failure, Report};
use obsidra_core::{Cancel, Entry};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::{Relaxed, SeqCst}};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, TryLockError};
use std::time::{Duration, Instant};

/// Fixed on purpose: what runs as root is never looked up in PATH or taken from the environment.
const HELPERS: [&str; 2] = ["/usr/lib/obsidra/obsidra-admin", "/usr/local/lib/obsidra/obsidra-admin"];
/// The folder of the helper in a package that has it elsewhere (NixOS, Guix), named when the app is built.
const LIBEXEC: Option<&str> = option_env!("OBSIDRA_LIBEXEC");
/// NixOS and Guix keep the programs that may become root in folders of their own.
const PKEXEC: [&str; 4] = ["/run/wrappers/bin/pkexec", "/run/privileged/bin/pkexec", "/usr/bin/pkexec", "/bin/pkexec"];
const POLICY: [&str; 4] = ["/usr/share/polkit-1/actions", "/usr/local/share/polkit-1/actions", "/run/current-system/sw/share/polkit-1/actions", "/run/current-system/profile/share/polkit-1/actions"];

fn helper() -> Option<PathBuf> {
    let known = LIBEXEC.map(|dir| Path::new(dir).join("obsidra-admin"));
    known.into_iter().chain(HELPERS.iter().filter(|_| LIBEXEC.is_none()).map(PathBuf::from)).find(|p| p.is_file())
}

/// Owner and mode of a folder and of what is in it: whether only root can exchange that. The store of Nix can be
/// written to by the group that builds packages, but its sticky bit keeps them from touching what is root's.
fn is_kept(dir: (u32, u32), inside: (u32, u32)) -> bool {
    dir.0 == 0 && inside.0 == 0 && (dir.1 & 0o022 == 0 || dir.1 & 0o1002 == 0o1000)
}

/// The folder or file through which somebody else than root could change this program, or put another one in its place.
fn weak_spot(program: &Path) -> Option<PathBuf> {
    let of = |path: &Path| std::fs::symlink_metadata(path).ok().map(|m| (m.uid(), m.mode()));
    let Ok(real) = program.canonicalize() else { return Some(program.into()) };
    if !of(&real).is_some_and(|(uid, mode)| uid == 0 && mode & 0o022 == 0) {
        return Some(real);
    }
    // Both ways to it: the one with links and the one without.
    let kept = |inside: &Path, dir: &Path| match (dir.metadata(), of(inside)) {
        (Ok(dir), Some(inside)) => is_kept((dir.uid(), dir.mode()), inside),
        _ => false,
    };
    [program, &real].into_iter().flat_map(|path| path.ancestors().zip(path.ancestors().skip(1))).find(|(inside, dir)| !kept(inside, dir)).map(|(_, dir)| dir.into())
}

/// The command that starts the helper, or a sentence about what is missing.
fn command() -> Result<Command, String> {
    // For tests and screenshots, which can not type a password. Not in a released app.
    #[cfg(debug_assertions)]
    if let Some(helper) = std::env::var_os("OBSIDRA_ADMIN_HELPER") {
        return Ok(Command::new(helper));
    }
    // Such a system is made from its configuration, and installing a package by hand would not help.
    let configure = LIBEXEC.map(|_| t!("The system does not know what Obsidra may ask for. Only its configuration can tell it: add the module of Obsidra and programs.obsidra.enable = true, then build the system again."));
    let pkexec = PKEXEC.iter().find(|p| Path::new(p).is_file()).ok_or(configure.unwrap_or_else(|| {
        t!("The program “pkexec” is not installed. It asks for the administrator's password. Install the package “polkit” (on Debian and Ubuntu “pkexec”).")
    }))?;
    let helper = helper().ok_or(t!("The helper program obsidra-admin is not installed. It comes with the packages of Obsidra; install one of those to work as administrator."))?;
    if let Some(place) = weak_spot(&helper) {
        return Err(t!("Others than the administrator can change {place}, so the helper program {helper} is not started. Only root may own it and write there.", place = place.display(), helper = helper.display()));
    }
    // It has to name this helper: a policy of another version would let the system ask for something vague.
    let name = format!("{}.policy", crate::APP_ID);
    let wanted = format!(">{}<", helper.display());
    if !POLICY.iter().any(|dir| std::fs::read_to_string(Path::new(dir).join(&name)).is_ok_and(|p| p.contains(&wanted))) {
        return Err(configure.map_or_else(|| t!("The file {policy}/{app_id}.policy is missing, so the system does not know what Obsidra may ask for. Install Obsidra again.", policy = POLICY[0], app_id = crate::APP_ID), Into::into));
    }
    let mut command = Command::new(pkexec);
    command.arg("--disable-internal-agent").arg(helper);
    Ok(command)
}

#[derive(Clone)]
pub enum Trouble {
    /// The password dialog was closed.
    Dismissed,
    Failed(String),
}

fn stopped() -> Trouble {
    Trouble::Failed(t!("The administrator helper stopped before it was done. Check the files before you try again.").into())
}

// ---- one helper for as long as a folder is shown as administrator

enum Stage {
    /// For the password.
    Asking,
    Ready,
    Over(Trouble),
}

/// What the thread that listens to the helper shares with those who wait for it.
struct Line {
    stage: Mutex<Stage>,
    turn: Condvar,
    jobs: Mutex<HashMap<u64, Sender<Event>>>,
}

/// A helper that runs as root. It ends when the last job is done with this and no view keeps it.
struct Session {
    say: Mutex<UnixStream>,
    line: Arc<Line>,
    next: AtomicU64,
    /// Until it ended.
    child: Arc<Mutex<Option<Child>>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Closing alone would not reach the helper: the thread that listens holds the same socket.
        let _ = self.say.get_mut().map(|s| s.shutdown(Shutdown::Write));
    }
}

/// The one that the views share.
static OPEN: Mutex<Option<Arc<Session>>> = Mutex::new(None);
static VIEWS: AtomicUsize = AtomicUsize::new(0);
/// Two password dialogs at once would only confuse.
static ASKING: Mutex<()> = Mutex::new(());

/// Held by a pane while it works as administrator. The rights end with the last one, or with the job that still runs then.
pub struct View(());

impl View {
    pub fn new() -> Self {
        VIEWS.fetch_add(1, SeqCst);
        View(())
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if VIEWS.fetch_sub(1, SeqCst) == 1 {
            drop(OPEN.lock().unwrap().take());
        }
    }
}

/// How often a waiting job looks whether it was cancelled or paused.
const LOOK: Duration = Duration::from_millis(60);
/// After "cancel" the helper removes what is unfinished. A dead network drive must not hold us longer.
const PATIENCE: Duration = Duration::from_secs(20);

impl Session {
    fn start() -> Result<Session, Trouble> {
        let failed = |e: std::io::Error| Trouble::Failed(t!("The administrator helper could not be started: {e}", e));
        // Not pipes: every program of the user can open those through /proc and would be root with ours.
        let (ours, theirs) = UnixStream::pair().map_err(failed)?;
        let theirs = OwnedFd::from(theirs);
        let mut command = command().map_err(Trouble::Failed)?;
        let mut child = command.stdin(theirs.try_clone().map_err(failed)?).stdout(theirs).stderr(Stdio::piped()).spawn().map_err(failed)?;
        // It holds the helper's end, and the end of that is how we notice the helper's.
        drop(command);
        let line = Arc::new(Line { stage: Mutex::new(Stage::Asking), turn: Condvar::new(), jobs: Mutex::default() });
        let (heard, from) = (line.clone(), ours.try_clone().map_err(failed)?);
        let stderr = child.stderr.take().expect("piped");
        let child = Arc::new(Mutex::new(Some(child)));
        let ended = child.clone();
        std::thread::spawn(move || {
            let mut refused = None;
            for text in BufReader::new(from).lines() {
                let Some(Reply { job, event }) = text.ok().and_then(|l| serde_json::from_str(&l).ok()) else { break };
                match event {
                    Event::Ready => {
                        *heard.stage.lock().unwrap() = Stage::Ready;
                        heard.turn.notify_all();
                    }
                    Event::Refused(why) if job == 0 => refused = Some(Trouble::Failed(tr(&why).into())),
                    // Whoever asked may be gone.
                    event => if let Some(to) = heard.jobs.lock().unwrap().get(&job) {
                        let _ = to.send(event);
                    }
                }
            }
            let mut complaint = String::new();
            let _ = stderr.take(4096).read_to_string(&mut complaint);
            let child = ended.lock().unwrap().take();
            let code = child.and_then(|mut c| c.wait().ok()).and_then(|s| s.code());
            // First the stage and then the jobs: `run` looks in the other order.
            *heard.stage.lock().unwrap() = Stage::Over(refused.unwrap_or_else(|| why_not(code, &complaint)));
            heard.turn.notify_all();
            heard.jobs.lock().unwrap().clear();
        });
        let session = Session { say: Mutex::new(ours), line, next: AtomicU64::new(1), child };
        session.send(&Hello { obsidra: PROTOCOL });
        Ok(session)
    }

    fn send(&self, what: &impl serde::Serialize) {
        let mut line = serde_json::to_vec(what).expect("plain data");
        line.push(b'\n');
        // When it is gone, the listening finds out.
        let _ = self.say.lock().unwrap().write_all(&line);
    }

    fn is_ready(&self) -> bool {
        matches!(*self.line.stage.lock().unwrap(), Stage::Ready)
    }

    /// Until the password was typed.
    fn wait(&self, control: &Control) -> Result<(), Trouble> {
        let mut stage = self.line.stage.lock().unwrap();
        loop {
            match &*stage {
                Stage::Ready => return Ok(()),
                Stage::Over(why) => return Err(why.clone()),
                Stage::Asking if control.canceller().is_cancelled() => {
                    // Closes the password dialog. Once pkexec became the helper this fails, and that ends with its line.
                    if let Some(child) = self.child.lock().unwrap().as_mut() {
                        let _ = child.kill();
                    }
                    return Err(Trouble::Dismissed);
                }
                Stage::Asking => stage = self.line.turn.wait_timeout(stage, LOOK).unwrap().0,
            }
        }
    }

    /// None when the helper ended before it touched the job, so that another one can do it.
    fn run(&self, job: &Job, control: &Control, ask: &Ask, hear: &mut dyn FnMut(Event)) -> Option<Result<Report, Trouble>> {
        let id = self.next.fetch_add(1, Relaxed);
        let (tx, events) = channel();
        self.line.jobs.lock().unwrap().insert(id, tx);
        let done = self.is_ready().then(|| self.follow(id, job, control, ask, hear, &events)).flatten();
        self.line.jobs.lock().unwrap().remove(&id);
        done
    }

    fn follow(&self, id: u64, job: &Job, control: &Control, ask: &Ask, hear: &mut dyn FnMut(Event), events: &Receiver<Event>) -> Option<Result<Report, Trouble>> {
        let say = |what| self.send(&Say { job: id, what });
        let first = Say { job: id, what: What::Do(Box::new(job.clone())) };
        // The helper would stop everything over a line that has no end.
        if serde_json::to_vec(&first).expect("plain data").len() >= LONGEST {
            return Some(Err(Trouble::Failed(t!("This is too much for one step as administrator. Do it in smaller parts, or save it in a folder of your own and copy it from there.").into())));
        }
        self.send(&first);
        let (mut begun, mut paused, mut cancelled) = (false, false, None::<Instant>);
        loop {
            match events.recv_timeout(LOOK) {
                Ok(Event::Begun) => begun = true,
                Ok(Event::Progress(p)) => control.mirror(&p),
                Ok(Event::Ask(conflict)) => say(What::Answer(ask(&conflict))),
                Ok(Event::Done(report)) => return Some(Ok(report)),
                Ok(Event::Refused(why)) => return Some(Err(Trouble::Failed(tr(&why).into()))),
                Ok(other) => hear(other),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return begun.then(|| Err(stopped())),
            }
            match cancelled {
                None if control.canceller().is_cancelled() => {
                    say(What::Cancel);
                    cancelled = Some(Instant::now());
                }
                Some(since) if since.elapsed() > PATIENCE => return Some(Err(stopped())),
                _ => {}
            }
            if control.is_paused() != paused {
                paused = !paused;
                say(What::Pause(paused));
            }
        }
    }
}

/// Why the helper ended.
fn why_not(code: Option<i32>, complaint: &str) -> Trouble {
    match code {
        Some(126) => Trouble::Dismissed,
        Some(127) if complaint.contains("agent") => Trouble::Failed(t!("Nothing on this desktop can ask for the administrator's password. Start a polkit agent, for example polkit-kde-agent or polkit-gnome.").into()),
        Some(127) => Trouble::Failed(t!("You were not allowed to work as administrator. The password was wrong too often, or your account is not an administrator.").into()),
        // The one before this protocol answers in a way we do not read, and complains about nothing.
        Some(2) if complaint.is_empty() => Trouble::Failed(t!("The app and its administrator helper are of different versions. Close all windows of Obsidra and start it again. If that does not help, install it again.").into()),
        _ => stopped(),
    }
}

/// The helper of the open views, or a new one after the password. Without a view it is for one job only.
fn session(control: &Control) -> Result<Arc<Session>, Trouble> {
    let open = || OPEN.lock().unwrap().clone().filter(|s| s.is_ready());
    if let Some(session) = open() {
        return Ok(session);
    }
    let _one = loop {
        match ASKING.try_lock() {
            Ok(one) => break one,
            Err(TryLockError::Poisoned(one)) => break one.into_inner(),
            Err(TryLockError::WouldBlock) if control.canceller().is_cancelled() => return Err(Trouble::Dismissed),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOOK),
        }
    };
    // Someone else may have asked in the meantime.
    if let Some(session) = open() {
        return Ok(session);
    }
    let session = Arc::new(Session::start()?);
    session.wait(control)?;
    let mut open = OPEN.lock().unwrap();
    // Under the lock, as the last view that goes empties it.
    if VIEWS.load(SeqCst) > 0 {
        *open = Some(session.clone());
    }
    Ok(session)
}

/// Runs one job and blocks until it is over; for worker threads.
pub fn talk(job: &Job, control: &Control, ask: &Ask, mut hear: impl FnMut(Event)) -> Result<Report, Trouble> {
    // The helper may end, after minutes without work, in the very moment it gets this.
    for _ in 0..2 {
        if let Some(done) = session(control)?.run(job, control, ask, &mut hear) {
            return done;
        }
    }
    Err(stopped())
}

/// The same for the transfers panel, where everything is a report.
pub fn report(job: &Job, control: &Control, ask: &Ask) -> Report {
    match talk(job, control, ask, drop) {
        Ok(mut report) => {
            // The helper speaks English: root's own settings have no say in the language here.
            report.failed.iter_mut().for_each(|f| f.why = tr(&f.why).into());
            for undo in report.undo.iter_mut().chain(&mut report.left) {
                match job {
                    Job::Do(request) => undo.label = obsidra_core::ops::label(request),
                    Job::Change { paths, .. } => undo.label = t!("Change permissions of {what}", what = super::what(paths)),
                    _ => {}
                }
            }
            report
        }
        Err(Trouble::Dismissed) => Report { cancelled: true, ..Report::default() },
        Err(Trouble::Failed(why)) => Report { failed: vec![Failure { path: PathBuf::new(), why, denied: false, no_trash: false }], ..Report::default() },
    }
}

fn no_questions(_: &obsidra_core::ops::Conflict) -> obsidra_core::ops::Choice {
    obsidra_core::ops::Choice { answer: obsidra_core::ops::Answer::Cancel, for_all: false }
}

/// The rows of a folder only root may read. Blocks.
pub fn rows(dir: &Path, cancel: &Cancel) -> Result<Vec<Entry>, Trouble> {
    let control = Control::default();
    let mut all = vec![];
    talk(&Job::List(dir.into()), &control, &no_questions, |event| if let Event::Rows(some) = event {
        all.extend(some);
    })?;
    if cancel.is_cancelled() { Err(Trouble::Dismissed) } else { Ok(all) }
}

// ---- editing a file of root

/// Copies that are open in an app right now. Not on the disk: this folder lives in memory, only the user
/// can enter it, and logging out empties it.
fn scratch() -> PathBuf {
    glib::user_runtime_dir().join("obsidra-edit").join(std::process::id().to_string())
}

/// Copies whose changes were not saved back.
struct Copy {
    dir: PathBuf,
    changed: Rc<Cell<bool>>,
    _monitor: gio::FileMonitor,
}

thread_local!(static COPIES: RefCell<Vec<Copy>> = const { RefCell::new(vec![]) });

/// At the end of the app. What was not saved back stays until the user logs out.
pub fn forget_copies() {
    COPIES.with_borrow_mut(|all| all.drain(..).filter(|c| !c.changed.get()).for_each(|c| _ = std::fs::remove_dir_all(&c.dir)));
    let _ = std::fs::remove_dir(scratch());
}

/// Opens a private copy of `file` in the user's own app, and offers to put it back whenever it is saved.
pub fn edit(window: &Window, file: PathBuf) {
    glib::spawn_future_local(glib::clone!(#[weak] window, async move {
        let asked = file.clone();
        let read = gio::spawn_blocking(move || {
            use std::os::unix::fs::DirBuilderExt;
            let name = asked.file_name().unwrap_or_default().to_owned();
            let failed = |e: std::io::Error| Trouble::Failed(t!("There is no private folder to work in: {e}", e));
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(scratch()).map_err(failed)?;
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = scratch().join(NEXT.fetch_add(1, Relaxed).to_string());
            std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(failed)?;
            let copy = dir.join(name);
            let mut seen = None;
            let done = talk(&Job::Read { file: asked, copy: copy.clone() }, &Control::default(), &no_questions, |event| if let Event::Stamp(stamp) = event {
                seen = Some(stamp);
            });
            if done.is_err() {
                let _ = std::fs::remove_dir_all(&dir);
            }
            done.map(|_| (dir, copy, seen))
        })
        .await;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match read {
            Ok(Ok((dir, copy, Some(seen)))) => follow(&window, file, dir, copy, seen),
            Ok(Err(Trouble::Dismissed)) => {}
            Ok(Err(Trouble::Failed(why))) => super::say(&window, &t!("“{name}” was not opened", name), &why),
            _ => super::say(&window, &t!("“{name}” was not opened", name), t!("The administrator helper gave no answer. Try again.")),
        }
    }));
}

fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| Stamp::from(&m))
}

fn follow(window: &Window, file: PathBuf, dir: PathBuf, copy: PathBuf, seen: Stamp) {
    // The folder and not the file: most editors write a new file and give it the old name.
    let Ok(monitor) = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { return };
    let changed = Rc::new(Cell::new(false));
    let (seen, last, busy) = (Rc::new(Cell::new(seen)), Rc::new(Cell::new(stamp(&copy))), Rc::new(Cell::new(false)));
    let app = window.application().and_downcast::<adw::Application>();
    monitor.connect_changed(glib::clone!(#[strong] changed, #[strong] copy, move |_, _, _, _| {
        if busy.replace(true) {
            return;
        }
        glib::spawn_future_local(glib::clone!(#[strong] app, #[strong] file, #[strong] copy, #[strong] seen, #[strong] last, #[strong] busy, #[strong] changed, async move {
            // Until the editor is done with it.
            loop {
                glib::timeout_future(Duration::from_millis(400)).await;
                let path = copy.clone();
                let now = gio::spawn_blocking(move || stamp(&path)).await.ok().flatten();
                if now.is_none() || now == last.get() {
                    break;
                }
                last.set(now);
                changed.set(true);
                let Some(app) = &app else { break };
                // The window it was opened from may be closed by now.
                let window = crate::working_window(app, file.parent().unwrap_or(Path::new("/")));
                let on = crate::viewer::window_of(&copy).unwrap_or_else(|| window.clone().upcast());
                if ask_to_save(&on, &file).await {
                    save(&window, &file, &copy, &seen, &changed).await;
                }
            }
            busy.set(false);
        }));
    }));
    COPIES.with_borrow_mut(|all| all.push(Copy { dir, changed, _monitor: monitor }));
    crate::pane::open_copy(window, &copy);
    window.toast(t!("This is a private copy. You are asked before it replaces the original."));
}

async fn ask_to_save(window: &gtk::Window, file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let dialog = adw::AlertDialog::new(Some(&t!("Save “{name}” as administrator?", name)), Some(&t!("You changed your copy. Saving replaces {file} for everyone who uses this computer.", file = file.display())));
    dialog.add_responses(&[("no", t!("Not now")), ("yes", t!("Save as administrator"))]);
    dialog.set_response_appearance("yes", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("no");
    window.present();
    dialog.choose_future(Some(window)).await == "yes"
}

async fn save(window: &Window, file: &Path, copy: &Path, seen: &Cell<Stamp>, changed: &Cell<bool>) {
    let job = Job::Write { copy: copy.into(), file: file.into(), seen: seen.get() };
    let done = gio::spawn_blocking(move || {
        let mut stamp = None;
        talk(&job, &Control::default(), &no_questions, |event| if let Event::Stamp(s) = event {
            stamp = Some(s);
        })
        .map(|_| stamp)
    })
    .await;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match done {
        Ok(Ok(Some(new))) => {
            seen.set(new);
            changed.set(false);
            let on = crate::viewer::window_of(copy).unwrap_or_else(|| window.clone().upcast());
            crate::viewer::tell(&on, &t!("Saved “{name}” as administrator", name));
            window.panes().iter().for_each(Pane::reload);
        }
        Ok(Err(Trouble::Dismissed)) => window.toast(t!("Not saved. Your copy is still open.")),
        Ok(Err(Trouble::Failed(why))) => super::say(window, &t!("“{name}” was not saved", name), &t!("{why}\n\nYour version is in {copy}", why, copy = copy.display())),
        _ => super::say(window, &t!("“{name}” was not saved", name), &t!("The administrator helper gave no answer.\n\nYour version is in {copy}", copy = copy.display())),
    }
}

/// By the permission bits: whether opening `entry` in the usual way would end in "read only" or not at all.
pub fn is_foreign(entry: &Entry) -> bool {
    // SAFETY: always succeeds.
    let me = unsafe { libc::geteuid() };
    me != 0 && entry.uid != me && entry.mode & 0o002 == 0
}

/// "Open as administrator": a file as a private copy, a folder in the pane.
pub fn open(window: &Window) {
    let pane = window.pane();
    match pane.one_selected() {
        Some(e) if !e.is_dir() => edit(window, e.path()),
        Some(e) => pane.navigate_as_admin(&e.path()),
        None => if let Some(dir) = pane.location().folder() {
            pane.navigate_as_admin(dir);
        }
    }
}

pub fn can_open(window: &Window) -> bool {
    let pane = window.pane();
    match pane.one_selected() {
        Some(e) => pane.on_disk() && !e.broken && if e.is_dir() { !pane.is_admin() } else { pane.is_admin() || is_foreign(&e) },
        None => pane.selected_count() == 0 && pane.location().folder().is_some() && !pane.is_admin(),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_can_exchange_the_helper() {
        let (root, someone) = ((0, 0o40755), (1000, 0o40755));
        assert!(is_kept((0, 0o40755), root));
        assert!(is_kept((0, 0o41775), root), "the store of Nix");
        assert!(!is_kept((0, 0o41775), someone) && !is_kept((0, 0o40755), someone));
        assert!(!is_kept((0, 0o40775), root) && !is_kept((0, 0o41777), root) && !is_kept(someone, root));
        // Links on the way are fine as long as they are root's.
        assert!(weak_spot(Path::new("/proc/self/exe")).is_some());
        let mine = tempfile::NamedTempFile::new().unwrap();
        assert!(weak_spot(mine.path()).is_some());
    }

    #[test]
    fn the_password_is_never_remembered() {
        let policy = include_str!("../../../../data/io.github.maremon7415.Obsidra.policy");
        assert!(policy.contains("<allow_active>auth_admin</allow_active>") && policy.contains("<allow_inactive>no</allow_inactive>") && policy.contains("<allow_any>no</allow_any>"));
        assert!(!policy.contains("_keep"));
    }
}
