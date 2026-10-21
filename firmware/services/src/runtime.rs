//! Control loop: owns the HAL, polls the application every `period_ms`, and
//! wakes HTTP long-polls / SSE streams when data changes.

use crate::Shared;
use stratumzero_core::hal::Hal;
use std::sync::Arc;
use std::time::Duration;

/// Run forever. `pre` is called with the HAL and the current monotonic time
/// before every poll (the simulator advances its world there).
pub fn run<H: Hal>(shared: Arc<Shared>, hal: &mut H, period_ms: u64, mut pre: impl FnMut(&mut H, u64)) -> ! {
    {
        let mut app = shared.lock();
        app.init(hal);
    }
    let mut last_seq = 0;
    loop {
        let now = (shared.now_us)();
        pre(hal, now);
        let seq = {
            let mut app = shared.lock();
            app.poll(hal);
            app.data_seq
        };
        if seq != last_seq {
            last_seq = seq;
            shared.changed.notify_all();
        }
        let spent_ms = ((shared.now_us)() - now) / 1000;
        std::thread::sleep(Duration::from_millis(period_ms.saturating_sub(spent_ms).max(1)));
    }
}
