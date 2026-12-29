//! Keeps the background features going after a fault.
//!
//! A panic ends only the thread or task it happens in. Left alone that is
//! worse than it sounds. The feature is gone until the next start, with
//! nothing on any display to say so. And a standard lock that was held at that
//! moment stays poisoned: every later `lock().unwrap()` panics too, and takes
//! the pages that read it along. Three things here stop that:
//!
//! - [`Mutex`] hands its value out after a panic as it did before.
//! - [`thread`] and [`task`] start a worker again when it ends on a panic.
//! - [`report`] writes every panic to a file, for whoever looks into it later.

use std::{
    any::Any,
    convert::Infallible,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{self, PoisonError, TryLockError},
    time::{Duration, Instant},
};

/// Every panic, and every new start of a worker. `feed::note` keeps it short.
pub const FILE: &str = ".local/faults.txt";
/// The wait before a worker starts again. It doubles up to `LONGEST` while the
/// worker keeps falling, and is back at this once a run lasted `CALM`.
const FIRST: Duration = if cfg!(test) { Duration::from_millis(10) } else { Duration::from_secs(2) };
const LONGEST: Duration = Duration::from_secs(300);
const CALM: Duration = Duration::from_secs(600);

pub type MutexGuard<'a, T> = sync::MutexGuard<'a, T>;

/// The standard lock without its poison.
///
/// What these locks guard is state that the next reading writes again. A
/// value that is half written for one turn is better than a feature that is
/// gone until the next start.
#[derive(Debug, Default)]
pub struct Mutex<T: ?Sized>(sync::Mutex<T>);
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self(sync::Mutex::new(value))
    }
}
impl<T: ?Sized> Mutex<T> {
    /// Never an error. It answers a `Result` so that the many places written
    /// for the standard lock, with `lock().unwrap()`, read the same with this.
    pub fn lock(&self) -> Result<MutexGuard<'_, T>, Infallible> {
        Ok(self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
    /// The value, unless someone holds it right now.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        match self.0.try_lock() {
            Ok(held) => Some(held),
            Err(TryLockError::Poisoned(held)) => Some(held.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

/// How long to wait before each new start.
struct Pace(Duration);
impl Pace {
    /// `ran` is how long the run that just ended lasted.
    fn wait(&mut self, ran: Duration) -> Duration {
        if ran >= CALM {
            self.0 = FIRST;
        }
        let now = self.0;
        self.0 = (now * 2).min(LONGEST);
        now
    }
}

/// A check names workers in `DOGLEG_FAULT`, with commas between. Each falls
/// once when it starts, which shows that it comes back.
fn asked(name: &str) -> bool {
    std::env::var("DOGLEG_FAULT").is_ok_and(|names| names.split(',').any(|n| n.trim() == name))
}
fn trip(name: &str) -> ! {
    panic!("{name} was asked to fall once, by DOGLEG_FAULT")
}
/// What a panic said.
fn said(fault: &(dyn Any + Send)) -> &str {
    let text = fault.downcast_ref::<&str>().copied();
    text.or_else(|| fault.downcast_ref::<String>().map(String::as_str)).unwrap_or("no message")
}
fn again(name: &str, fault: &(dyn Any + Send), wait: Duration) {
    let line = format!("{name} stopped on a fault and starts again in {} s", wait.as_secs());
    tracing::error!(fault = said(fault), "{line}");
    crate::feed::note(FILE, &line);
}

/// Runs `work` on a thread of its own, and again each time it ends on a panic.
/// Each start is a new call: what `work` builds inside itself is built anew,
/// and what it took along from outside is as the last run left it.
pub fn thread(name: &'static str, mut work: impl FnMut() + Send + 'static) {
    let run = move || {
        let (mut pace, mut fall) = (Pace(FIRST), asked(name));
        loop {
            let began = Instant::now();
            let end = catch_unwind(AssertUnwindSafe(|| {
                if std::mem::take(&mut fall) {
                    trip(name);
                }
                work()
            }));
            let Err(fault) = end else { return };
            let wait = pace.wait(began.elapsed());
            again(name, &*fault, wait);
            std::thread::sleep(wait);
        }
    };
    // As `std::thread::spawn`: a system that has no thread left at the start
    // is not one to run on.
    std::thread::Builder::new().name(name.into()).spawn(run).expect("failed to spawn thread");
}

/// Runs the task that `make` builds from `state`, and a new one each time it
/// ends on a panic. A task that returns is done.
pub fn task<S, F>(name: &'static str, state: S, make: impl Fn(S) -> F + Send + 'static)
where
    S: Clone + Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let (mut pace, mut fall) = (Pace(FIRST), asked(name));
        loop {
            let began = Instant::now();
            let (work, fall) = (make(state.clone()), std::mem::take(&mut fall));
            let run = tokio::spawn(async move {
                if fall {
                    trip(name);
                }
                work.await
            });
            let wait = match run.await {
                Err(end) if end.is_panic() => {
                    let wait = pace.wait(began.elapsed());
                    again(name, &*end.into_panic(), wait);
                    wait
                }
                // Done, or the server is closing.
                _ => return,
            };
            tokio::time::sleep(wait).await;
        }
    });
}

/// From here on every panic is written down, in whatever thread or task it
/// happens, after the usual lines on the terminal.
pub fn report() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |fault| {
        usual(fault);
        let thread = std::thread::current();
        // The place in the code, and what it said. Kept to one short line: a
        // message can quote what it choked on.
        let line = format!("{}: {fault}", thread.name().unwrap_or("unnamed")).replace('\n', " ");
        let line: String = line.chars().take(400).collect();
        crate::feed::note(FILE, &line);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    };

    #[test]
    fn a_lock_outlives_a_panic() {
        let kept = Arc::new(Mutex::new(vec![1]));
        let held = kept.clone();
        let fell = std::thread::spawn(move || {
            let mut list = held.lock().unwrap();
            list.push(2);
            panic!("with the lock held");
        })
        .join();
        assert!(fell.is_err());
        // The standard lock would answer an error here from now on.
        assert_eq!(*kept.lock().unwrap(), [1, 2]);
        kept.lock().unwrap().push(3);
        assert_eq!(kept.try_lock().map(|list| list.len()), Some(3));
        let held = kept.lock().unwrap();
        assert!(kept.try_lock().is_none());
        drop(held);
    }

    #[test]
    fn a_thread_starts_again_until_it_ends_by_itself() {
        let (tell, told) = mpsc::channel();
        let starts = Arc::new(AtomicU32::new(0));
        let (count, state) = (starts.clone(), Arc::new(Mutex::new(0)));
        thread("test worker", move || {
            let n = count.fetch_add(1, Ordering::SeqCst);
            let mut held = state.lock().unwrap();
            *held += 10;
            // Twice with its lock held, then it ends as it should.
            assert!(n >= 2, "run {n} falls");
            tell.send(*held).unwrap();
        });
        // What it took along is as the runs before left it.
        assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(30));
        // It returned, so nothing starts it a fourth time.
        std::thread::sleep(FIRST * 12);
        assert_eq!(starts.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_task_starts_again_until_it_ends_by_itself() {
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let starts = Arc::new(AtomicU32::new(0));
        task("test task", (starts.clone(), tell), |(starts, tell)| async move {
            let n = starts.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            assert!(n >= 2, "run {n} falls");
            tell.send(n).unwrap();
        });
        let last = tokio::time::timeout(Duration::from_secs(20), told.recv()).await;
        assert_eq!(last, Ok(Some(2)));
        tokio::time::sleep(FIRST * 12).await;
        assert_eq!(starts.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn the_wait_grows_and_starts_over_after_a_calm_run() {
        let mut pace = Pace(FIRST);
        let quick = Duration::from_secs(1);
        let waits: Vec<_> = (0..4).map(|_| pace.wait(quick)).collect();
        assert_eq!(waits, [FIRST, FIRST * 2, FIRST * 4, FIRST * 8]);
        for _ in 0..40 {
            pace.wait(quick);
        }
        assert_eq!(pace.wait(quick), LONGEST);
        assert_eq!(pace.wait(CALM), FIRST);
        assert_eq!(pace.wait(quick), FIRST * 2);
    }

    #[test]
    fn a_panic_says_what_it_said() {
        let text = catch_unwind(|| panic!("plain")).unwrap_err();
        assert_eq!(said(&*text), "plain");
        let made = catch_unwind(|| panic!("made of {}", 2)).unwrap_err();
        assert_eq!(said(&*made), "made of 2");
        let other = catch_unwind(|| std::panic::panic_any(7)).unwrap_err();
        assert_eq!(said(&*other), "no message");
    }
}
