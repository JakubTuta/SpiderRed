//! Running blocking calls (Windows APIs, SQLite) off the async runtime (CLAUDE.md section 5).

use spiderred_core::net_source::NetSourceError;
use spiderred_store::StoreError;

/// An error type that can say "the thread that ran the call died".
pub(crate) trait TaskFailure {
    /// The error for a call whose thread panicked or was cancelled.
    fn task_failed() -> Self;
}

impl TaskFailure for NetSourceError {
    fn task_failed() -> Self {
        Self::TaskFailed
    }
}

impl TaskFailure for StoreError {
    fn task_failed() -> Self {
        Self::TaskFailed
    }
}

/// Runs `work` on a blocking thread. When that thread dies, the error is logged and the answer
/// is the error type's own "task failed".
pub(crate) async fn blocking<T, E>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, E>
where
    T: Send + 'static,
    E: TaskFailure + Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) => {
            tracing::error!(%error, "a blocking task failed");
            Err(E::task_failed())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gives_the_answer_of_the_call() {
        let answer = blocking(|| Ok::<_, StoreError>(7)).await.unwrap();
        assert_eq!(answer, 7);
        let error = blocking(|| Err::<u8, _>(NetSourceError::Offline))
            .await
            .unwrap_err();
        assert!(matches!(error, NetSourceError::Offline));
    }

    #[tokio::test]
    #[allow(clippy::panic, reason = "the test needs a call that panics")]
    async fn says_the_task_failed_when_the_thread_panics() {
        let store = blocking(|| -> Result<(), StoreError> { panic!("boom") }).await;
        assert!(matches!(store, Err(StoreError::TaskFailed)));
        let net = blocking(|| -> Result<(), NetSourceError> { panic!("boom") }).await;
        assert!(matches!(net, Err(NetSourceError::TaskFailed)));
    }
}
