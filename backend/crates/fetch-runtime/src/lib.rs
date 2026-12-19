pub mod budget;
pub mod cache;
pub mod lock;
pub mod policy;

pub use budget::{BudgetReservation, reserve_budget, reserve_daily_budget};
pub use cache::{
    ConditionalHeaders, ErrorStatus, conditional_headers, record_error, record_not_modified,
    record_request_error, record_success, request_next_allowed_at,
};
pub use lock::with_source_lock;

#[derive(Debug, thiserror::Error)]
pub enum FetchRuntimeError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("unknown source: {0}")]
    UnknownSource(String),
}

pub type Result<T> = std::result::Result<T, FetchRuntimeError>;
