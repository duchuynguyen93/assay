/// Nothing to hold off Windows.
pub struct RunningGuard;

pub fn running_mutex() -> RunningGuard {
    RunningGuard
}
