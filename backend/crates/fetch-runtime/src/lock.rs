use std::future::Future;

use sqlx::PgPool;

use crate::Result;

pub async fn with_source_lock<F, T>(
    pool: &PgPool,
    source_key: &str,
    operation: F,
) -> Result<Option<T>>
where
    F: Future<Output = Result<T>>,
{
    let mut tx = pool.begin().await?;
    let acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(source_key)
            .fetch_one(&mut *tx)
            .await?;

    if !acquired {
        tx.rollback().await?;
        return Ok(None);
    }

    let value = operation.await?;
    tx.commit().await?;
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn lock_is_exclusive_and_released_after_the_operation(pool: PgPool) {
        let outer = with_source_lock(&pool, "RRL", async {
            let inner = with_source_lock(&pool, "RRL", async { Ok(1) }).await?;
            Ok(inner.is_none())
        })
        .await
        .unwrap()
        .unwrap();
        assert!(outer, "the nested acquisition must lose the lock");

        let again = with_source_lock(&pool, "RRL", async { Ok(7) })
            .await
            .unwrap();
        assert_eq!(again, Some(7), "the lock must be released after commit");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn lock_is_released_after_an_operation_error(pool: PgPool) {
        let failed = with_source_lock(&pool, "RRL", async {
            Err::<(), _>(crate::FetchRuntimeError::UnknownSource("x".into()))
        })
        .await;
        assert!(failed.is_err());

        let again = with_source_lock(&pool, "RRL", async { Ok(11) })
            .await
            .unwrap();
        assert_eq!(
            again,
            Some(11),
            "an error must roll back and release the lock"
        );
    }
}
