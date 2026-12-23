//! Where work runs that must not run on the UI thread.
//!
//! Three lanes, so that no kind of work can hold up another:
//!
//! - [`read`]: anything the user is waiting to see (listings, page lists, a
//!   chapter's context). Runs at high priority.
//! - [`WriteLane`]: every change to the database, one after the other in the
//!   order they were asked for, so a later write can never be overtaken by an
//!   earlier one.
//! - [`Slots`]: decoding pictures. At most a few at once, handed out by the
//!   services that decode, so a fast scroll never fills the thread pool.
//!
//! The thread pool is GPUI's own (one thread per core). Decodes never take all
//! of it, which is what keeps the first lane free: a page list used to queue
//! behind the decodes a fast scroll had started, and the scroll stopped at the
//! strip's end until it arrived.

use std::{
    num::NonZero,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures::{StreamExt as _, channel::mpsc, channel::oneshot};
use gpui_kit::{App, BackgroundExecutor, Priority, Task};

/// The answer to something asked of the core: arrives later, or not at all if
/// the task is dropped.
pub type Reply<T> = Task<Result<T, String>>;

/// Runs a blocking read off the UI thread, ahead of any decoding.
pub fn read<T: Send + 'static>(
    executor: &BackgroundExecutor,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Reply<T> {
    executor.spawn_with_priority(Priority::High, async move { guarded(work) })
}

/// Runs `work`, turning a panic into an error: one broken file must not take
/// the whole app down.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("the operation failed unexpectedly".to_string()))
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs writes one after the other, in the order they were given.
pub struct WriteLane {
    jobs: mpsc::UnboundedSender<Job>,
    /// Ends once the sender is gone and every job has run.
    worker: Task<()>,
}

impl WriteLane {
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let (jobs, mut waiting) = mpsc::unbounded::<Job>();
        let worker = executor.spawn_with_priority(Priority::High, async move {
            while let Some(job) = waiting.next().await {
                job();
            }
        });
        Self { jobs, worker }
    }

    /// Queues a write and answers with its result. The write happens even if
    /// the answer is dropped.
    pub fn write<T: Send + 'static>(
        &self,
        executor: &BackgroundExecutor,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Reply<T> {
        let (answer, answered) = oneshot::channel();
        let queued = self.jobs.unbounded_send(Box::new(move || {
            // Nobody may be waiting for it; the write is done either way.
            let _ = answer.send(guarded(work));
        }));
        executor.spawn(async move {
            if queued.is_err() {
                return Err("the app is closing".to_string());
            }
            answered
                .await
                .unwrap_or_else(|_| Err("the app is closing".to_string()))
        })
    }

    /// Closes the lane and gives what is still queued up to `limit` to land.
    /// Returns whether everything did.
    pub fn close(self, limit: Duration, cx: &App) -> bool {
        self.jobs.close_channel();
        cx.foreground_executor()
            .block_with_timeout(limit, self.worker)
            .is_ok()
    }
}

/// How many pictures may be decoded at once: two threads are always left for
/// reads and writes, and past four a page decode is limited by memory
/// bandwidth, not by cores.
pub fn decode_slots() -> usize {
    slots_for(std::thread::available_parallelism().map_or(2, NonZero::get))
}

fn slots_for(cores: usize) -> usize {
    cores.saturating_sub(2).clamp(1, 4)
}

/// A fixed number of places for work to run in. Cheap to clone; clones share
/// the places.
#[derive(Clone)]
pub struct Slots {
    free: Arc<AtomicUsize>,
}

/// One taken place, free again when dropped.
pub struct Slot {
    free: Arc<AtomicUsize>,
}

impl Slots {
    pub fn new(count: usize) -> Self {
        Self {
            free: Arc::new(AtomicUsize::new(count)),
        }
    }

    /// Takes a place if there is one.
    pub fn take(&self) -> Option<Slot> {
        self.free
            .try_update(Ordering::AcqRel, Ordering::Acquire, |free| {
                free.checked_sub(1)
            })
            .is_ok()
            .then(|| Slot {
                free: Arc::clone(&self.free),
            })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.free.fetch_add(1, Ordering::AcqRel);
    }
}

/// Runs a decode in a place taken beforehand. Low priority: whatever else is
/// waiting for a thread goes first.
pub fn decode<T: Send + 'static>(
    executor: &BackgroundExecutor,
    slot: Slot,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Reply<T> {
    executor.spawn_with_priority(Priority::Low, async move {
        let result = guarded(work);
        // Free before the answer is handled, so the next decode can start.
        drop(slot);
        result
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    async fn writes_land_in_the_order_they_were_asked_for(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let lane = WriteLane::new(&executor);
        let log = Arc::new(Mutex::new(Vec::new()));
        let answers: Vec<_> = (0..20)
            .map(|number| {
                let log = Arc::clone(&log);
                lane.write(&executor, move || {
                    log.lock().unwrap().push(number);
                    Ok(number)
                })
            })
            .collect();
        for (number, answer) in answers.into_iter().enumerate() {
            assert_eq!(answer.await, Ok(number));
        }
        assert_eq!(*log.lock().unwrap(), (0..20).collect::<Vec<_>>());
    }

    #[gpui_kit::test]
    async fn a_write_nobody_waits_for_still_happens(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let lane = WriteLane::new(&executor);
        let done = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&done);
        drop(lane.write(&executor, move || {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }));
        cx.run_until_parked();
        assert_eq!(done.load(Ordering::Relaxed), 1);
    }

    #[gpui_kit::test]
    async fn a_panicking_write_is_an_error_and_the_lane_goes_on(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let lane = WriteLane::new(&executor);
        let broken = lane.write::<()>(&executor, || panic!("broken file"));
        let next = lane.write(&executor, || Ok(7));
        assert!(broken.await.is_err());
        assert_eq!(next.await, Ok(7));
    }

    #[gpui_kit::test]
    fn closing_the_lane_lets_what_is_queued_land(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let lane = WriteLane::new(&executor);
        let done = Arc::new(AtomicUsize::new(0));
        for _ in 0..5 {
            let counter = Arc::clone(&done);
            drop(lane.write(&executor, move || {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }));
        }
        assert!(cx.update(|cx| lane.close(Duration::from_secs(2), cx)));
        assert_eq!(done.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn slots_are_given_out_once_and_come_back() {
        let slots = Slots::new(2);
        let first = slots.take();
        let second = slots.clone().take();
        assert!(first.is_some() && second.is_some());
        assert!(slots.take().is_none());
        drop(first);
        assert!(slots.take().is_some());
    }

    /// The pool has a thread per core, and two at the least. With every slot
    /// taken by a decode that never ends, a read still finds a thread.
    #[test]
    fn decoding_always_leaves_a_thread_for_the_rest() {
        for cores in 1..=64 {
            let pool = cores.max(2);
            let slots = slots_for(cores);
            assert!((1..=4).contains(&slots) && slots < pool, "{cores} cores");
        }
    }
}
