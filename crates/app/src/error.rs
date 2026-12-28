use mortgage_domain::access::Perm;
use mortgage_domain::ledger::LedgerError;

#[derive(thiserror::Error, Debug)]
pub enum AppError {
    /// The actor's role lacks a permission. Carries the permission so the screen can name it.
    #[error("Your role can’t do this.")]
    Denied(Perm),
    #[error("{0}")]
    Refused(String),
    /// Also returned for records of another tenant, so their existence is not revealed.
    #[error("That record isn’t in this workspace.")]
    NotFound,
    #[error("The workspace is locked.")]
    Locked,
    #[error("That passphrase doesn’t open this workspace.")]
    WrongPassphrase,
    #[error("The workspace file could not be read or saved.")]
    Storage(#[from] rusqlite::Error),
    #[error("The workspace file could not be read or saved.")]
    Io(#[from] std::io::Error),
    #[error("The request was not understood.")]
    Format(#[from] serde_json::Error),
    #[error("A stored credential could not be opened.")]
    Secret,
}
impl From<LedgerError> for AppError {
    fn from(e: LedgerError) -> Self {
        AppError::Refused(e.to_string())
    }
}
pub type Res<T> = Result<T, AppError>;
pub fn refuse<T>(s: impl Into<String>) -> Res<T> {
    Err(AppError::Refused(s.into()))
}
