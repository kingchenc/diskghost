//! Work that takes longer than an answer may: each runs in a thread of its own, is asked
//! for by its name, and can be stopped.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use diskghost_core::{human_size, phase, Progress};
use serde_json::{json, Value};

/// So many run at once. One more is refused, not lined up: who asks hears why.
const RUNNING_MOST: usize = 4;
/// Of so many that ended the result is kept: that of a whole drive is large.
const KEPT_MOST: usize = 4;

pub enum State<T> {
    Running,
    Done(Arc<T>),
    Failed(String),
    Stopped,
}

pub struct Job<T> {
    pub id: String,
    /// In words, for the list of jobs.
    pub what: String,
    pub progress: Progress,
    began: Instant,
    state: Mutex<State<T>>,
    ended: Condvar,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<T> Job<T> {
    /// What came of it; nothing while it runs.
    pub fn result(&self) -> Option<Result<Arc<T>, String>> {
        match &*lock(&self.state) {
            State::Running => None,
            State::Done(done) => Some(Ok(done.clone())),
            State::Failed(why) => Some(Err(why.clone())),
            State::Stopped => Some(Err(format!("{} was stopped", self.id))),
        }
    }

    /// Wait until it has ended, no longer than `most`.
    pub fn wait(&self, most: Duration) {
        let running = |s: &mut State<T>| matches!(s, State::Running);
        drop(
            self.ended
                .wait_timeout_while(lock(&self.state), most, running),
        );
    }

    /// How far it is.
    pub fn view(&self) -> Value {
        let state = match &*lock(&self.state) {
            State::Running => "running",
            State::Done(_) => "done",
            State::Failed(_) => "failed",
            State::Stopped => "stopped",
        };
        let mut view = json!({"job": self.id, "what": self.what, "state": state});
        if state == "running" {
            view["seconds"] = self.began.elapsed().as_secs().into();
            view["doing"] = self.doing().into();
        }
        view
    }

    pub fn doing(&self) -> String {
        let p = &self.progress;
        let doing = match p.phase() {
            phase::SAMPLE => "comparing the ends of files",
            phase::HASH => "reading files whole",
            phase::PLAN => "comparing files",
            _ => return format!("listing: {} files, {}", p.files(), human_size(p.bytes())),
        };
        let of = p.total_files();
        format!("{doing}: {} of {of}", p.files())
    }
}

/// The oldest first.
type List<T> = Mutex<Vec<Arc<Job<T>>>>;

/// The job ended with `state`. In the same step what is over goes: whoever looks at the
/// list never sees more that ended than are kept.
fn end<T>(all: &List<T>, job: &Job<T>, state: State<T>) {
    let mut list = lock(all);
    *lock(&job.state) = state;
    let ended = |j: &Arc<Job<T>>| j.result().is_some();
    let mut over = (list.iter().filter(|j| ended(j)).count()).saturating_sub(KEPT_MOST);
    let (old, stay): (Vec<_>, Vec<_>) = list.drain(..).partition(|j| {
        let goes = over > 0 && ended(j);
        over -= usize::from(goes);
        goes
    });
    *list = stay;
    drop(list);
    job.ended.notify_all();
    // A large result takes its time to go: nobody waits for that.
    drop(old);
}

pub struct Jobs<T> {
    all: Arc<List<T>>,
    last: AtomicU64,
}

impl<T: Send + Sync + 'static> Jobs<T> {
    pub fn new() -> Jobs<T> {
        Jobs {
            all: Arc::default(),
            last: AtomicU64::new(0),
        }
    }

    pub fn start(
        &self,
        what: String,
        work: impl FnOnce(&Progress) -> Result<T, String> + Send + 'static,
    ) -> Result<Arc<Job<T>>, String> {
        let mut all = lock(&self.all);
        if all.iter().filter(|j| j.result().is_none()).count() >= RUNNING_MOST {
            return Err(format!(
                "{RUNNING_MOST} jobs run already: wait for one with job_result, or stop one with cancel_job"
            ));
        }
        let job = Arc::new(Job {
            id: format!("job-{}", self.last.fetch_add(1, Ordering::Relaxed) + 1),
            what,
            progress: Progress::default(),
            began: Instant::now(),
            state: Mutex::new(State::Running),
            ended: Condvar::new(),
        });
        let (own, list) = (job.clone(), self.all.clone());
        let run = move || {
            let done = catch_unwind(AssertUnwindSafe(|| work(&own.progress)));
            let state = match done {
                _ if own.progress.cancelled() => State::Stopped,
                Ok(Ok(done)) => State::Done(Arc::new(done)),
                Ok(Err(why)) => State::Failed(why),
                Err(_) => State::Failed("a fault in Diskghost itself ended this".into()),
            };
            end(&list, &own, state);
        };
        let thread = std::thread::Builder::new().name(job.id.clone());
        thread.spawn(run).map_err(|e| e.to_string())?;
        all.push(job.clone());
        Ok(job)
    }

    pub fn get(&self, id: &str) -> Result<Arc<Job<T>>, String> {
        let all = lock(&self.all);
        let job = all.iter().find(|j| j.id == id).cloned();
        job.ok_or_else(|| {
            format!("there is no job of that name (any more: the last {KEPT_MOST} that ended are kept). list_jobs names those there are; what is gone has to be started anew")
        })
    }

    pub fn list(&self) -> Vec<Arc<Job<T>>> {
        lock(&self.all).clone()
    }

    /// Stop all of them, and wait for that no longer than `most`.
    pub fn stop_all(&self, most: Duration) {
        let (all, began) = (self.list(), Instant::now());
        for job in &all {
            job.progress.cancel();
        }
        for job in &all {
            job.wait(most.saturating_sub(began.elapsed()));
        }
    }
}
