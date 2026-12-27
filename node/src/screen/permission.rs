//! Permission checks for the built-in macOS screen.

use std::sync::atomic::{AtomicBool, Ordering};

/// One per permission in the node process. Remember only the request,
/// never the answer: macOS can grant or revoke access between checks.
pub(super) struct PromptOnce(AtomicBool);

impl PromptOnce {
    pub(super) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub(super) fn allowed(
        &self,
        preflight: impl FnOnce() -> bool,
        request: impl FnOnce() -> bool,
    ) -> bool {
        // Claim the prompt before calling macOS: a new stream can start
        // while a cancelled stream's capture task is still running.
        preflight() || (!self.0.swap(true, Ordering::Relaxed) && request())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preapproved_streams_do_not_prompt_or_consume_the_first_request() {
        let permission = PromptOnce::new();
        let mut requests = 0;
        let mut open = |granted| {
            permission.allowed(
                || granted,
                || {
                    assert!(!granted);
                    requests += 1;
                    false
                },
            )
        };
        assert!(open(true));
        assert!(open(true));
        assert!(!open(false));
        assert_eq!(requests, 1);
    }

    #[test]
    fn reconnects_recheck_after_denial_grant_and_revocation_without_prompting_again() {
        let permission = PromptOnce::new();
        assert!(!permission.allowed(|| false, || false));
        assert!(!permission.allowed(|| false, || true));
        assert!(permission.allowed(|| true, || false));
        assert!(!permission.allowed(|| false, || true));
    }

    #[test]
    fn overlapping_streams_cannot_request_again_or_reuse_the_first_answer() {
        let permission = PromptOnce::new();
        let request = || {
            assert!(!permission.allowed(|| false, || true));
            true
        };
        assert!(permission.allowed(|| false, request));
        assert!(!permission.allowed(|| false, || true));
    }
}
