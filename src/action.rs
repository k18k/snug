//! What the user asks of the server with one tap.

use uxide::prelude::*;

use crate::error::{Error, explain};

/// Does it once: another tap while it still runs changes nothing. `busy` belongs to everything on
/// the screen that must not run at the same time. Says what went wrong under the title `problem`.
pub fn run(
    busy: Signal<bool>,
    problem: &'static str,
    work: impl Future<Output = Result<(), Error>> + 'static,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    spawn(async move {
        let done = work.await;
        busy.set(false);
        if let Err(error) = done {
            alert(problem, &explain(&error));
        }
    });
}
