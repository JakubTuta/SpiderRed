/// Anything that can go wrong while using the database.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database file or its folder could not be prepared.
    #[error("could not prepare the database location: {0}")]
    Io(#[from] std::io::Error),
    /// SQLite reported an error.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Applying a schema migration failed.
    #[error("database migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// Stored data is not in the expected form.
    #[error("stored data is invalid: {0}")]
    Corrupt(String),
    /// The thread that ran a database call panicked or was cancelled.
    #[error("a database task failed")]
    TaskFailed,
}
