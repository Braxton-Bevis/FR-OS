//! First-use, retry and preparation policy for on-demand HQ stems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Idle,
    Confirm,
    Prepare,
}

pub(super) fn action(
    requested: bool,
    can_prepare: bool,
    needs_download: bool,
    failed: bool,
) -> Action {
    if !requested || !can_prepare {
        Action::Idle
    } else if needs_download || failed {
        Action::Confirm
    } else {
        Action::Prepare
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_and_retry_wait_for_consent() {
        assert_eq!(action(true, true, true, false), Action::Confirm);
        assert_eq!(action(true, true, false, true), Action::Confirm);
        assert_eq!(action(false, true, true, false), Action::Idle);
    }

    #[test]
    fn installed_hq_starts_directly_on_a_request() {
        assert_eq!(action(true, true, false, false), Action::Prepare);
        assert_eq!(action(false, true, false, false), Action::Idle);
    }

    #[test]
    fn no_duplicate_work_for_active_jobs_native_or_cached_stems() {
        for needs_download in [false, true] {
            assert_eq!(action(true, false, needs_download, false), Action::Idle);
        }
    }
}
