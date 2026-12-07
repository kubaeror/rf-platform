use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use crate::{FetchRuntimeError, Result};

const BUDGET_WINDOW: Duration = Duration::hours(24);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BudgetWindow {
    Rolling24h,
    UtcDay,
}

pub struct BudgetReservation {
    pub allowed: bool,
    pub used_today: i64,
    pub daily_limit: Option<i64>,
    pub next_allowed_at: Option<DateTime<Utc>>,
}

pub async fn reserve_budget(
    pool: &PgPool,
    source_key: &str,
    now: DateTime<Utc>,
) -> Result<BudgetReservation> {
    reserve_budget_window(pool, source_key, now, BudgetWindow::Rolling24h).await
}

/// Reserves from a budget that resets at UTC midnight, for sources whose
/// upstream quota is published per calendar day.
pub async fn reserve_daily_budget(
    pool: &PgPool,
    source_key: &str,
    now: DateTime<Utc>,
) -> Result<BudgetReservation> {
    reserve_budget_window(pool, source_key, now, BudgetWindow::UtcDay).await
}

async fn reserve_budget_window(
    pool: &PgPool,
    source_key: &str,
    now: DateTime<Utc>,
    window: BudgetWindow,
) -> Result<BudgetReservation> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_budget
             (source_key, daily_limit, window_started_at, min_interval_secs)
         SELECT key, daily_budget, $2, COALESCE(refresh_interval_secs, 60)
         FROM source_catalog
         WHERE key = $1
         ON CONFLICT (source_key) DO NOTHING",
    )
    .bind(source_key)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    #[derive(sqlx::FromRow)]
    struct BudgetRow {
        daily_limit: Option<i64>,
        used_today: i64,
        window_started_at: DateTime<Utc>,
        min_interval_secs: i32,
        last_request_at: Option<DateTime<Utc>>,
        next_allowed_at: Option<DateTime<Utc>>,
    }

    let row = sqlx::query_as::<_, BudgetRow>(
        "SELECT daily_limit, used_today, window_started_at, min_interval_secs,
                last_request_at, next_allowed_at
         FROM fetch_budget
         WHERE source_key = $1
         FOR UPDATE",
    )
    .bind(source_key)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        tx.rollback().await?;
        return Err(FetchRuntimeError::UnknownSource(source_key.to_string()));
    };

    let mut used_today = row.used_today;
    let mut window_started_at = row.window_started_at;
    let interval_end = row
        .last_request_at
        .map(|last| last + Duration::seconds(i64::from(row.min_interval_secs)));
    let mut next_allowed_at = row.next_allowed_at.max(interval_end);

    match window {
        BudgetWindow::Rolling24h => {
            if now - window_started_at >= BUDGET_WINDOW {
                used_today = 0;
                window_started_at = now;
            }
        }
        BudgetWindow::UtcDay => {
            let today = now
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("midnight is valid")
                .and_utc();
            if window_started_at < today {
                used_today = 0;
                window_started_at = today;
                // A gate written by the previous calendar day must not delay
                // the first request of the new day.
                next_allowed_at = interval_end;
            }
        }
    }

    let within_interval = next_allowed_at.is_some_and(|next| next > now);
    let at_limit = row.daily_limit.is_some_and(|limit| used_today >= limit);
    let allowed = !within_interval && !at_limit;

    if allowed {
        used_today += 1;
        next_allowed_at = Some(now + Duration::seconds(i64::from(row.min_interval_secs)));
    } else if at_limit && !within_interval {
        next_allowed_at = Some(match window {
            BudgetWindow::Rolling24h => window_started_at + BUDGET_WINDOW,
            BudgetWindow::UtcDay => now
                .date_naive()
                .succ_opt()
                .unwrap_or(now.date_naive())
                .and_hms_opt(0, 5, 0)
                .expect("00:05 is valid")
                .and_utc(),
        });
    }

    sqlx::query(
        "UPDATE fetch_budget
         SET daily_limit = $2, used_today = $3, window_started_at = $4,
             min_interval_secs = $5,
             last_request_at = CASE WHEN $6 THEN $7 ELSE last_request_at END,
             next_allowed_at = $8
         WHERE source_key = $1",
    )
    .bind(source_key)
    .bind(row.daily_limit)
    .bind(used_today)
    .bind(window_started_at)
    .bind(row.min_interval_secs)
    .bind(allowed)
    .bind(now)
    .bind(next_allowed_at)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(BudgetReservation {
        allowed,
        used_today,
        daily_limit: row.daily_limit,
        next_allowed_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn first_reservation_allows_and_second_waits_for_min_interval(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 10, refresh_interval_secs = 60 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();

        let first = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(first.allowed);
        assert_eq!(first.used_today, 1);
        assert_eq!(first.daily_limit, Some(10));

        let second = reserve_budget(&pool, "RRL", at(1)).await.unwrap();
        assert!(!second.allowed);
        assert_eq!(second.used_today, 1);
        assert_eq!(second.next_allowed_at, Some(at(60)));

        let third = reserve_budget(&pool, "RRL", at(60)).await.unwrap();
        assert!(third.allowed);
        assert_eq!(third.used_today, 2);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn daily_limit_zero_blocks_every_request(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 0, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();

        let reservation = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(!reservation.allowed);
        assert_eq!(reservation.used_today, 0);
        assert_eq!(reservation.daily_limit, Some(0));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn exactly_24h_old_window_resets_but_one_second_short_does_not(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 5, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();
        reserve_budget(&pool, "RRL", at(0)).await.unwrap();

        sqlx::query(
            "UPDATE fetch_budget SET used_today = 5, window_started_at = $1 WHERE source_key = 'RRL'",
        )
        .bind(at(-24 * 3600))
        .execute(&pool)
        .await
        .unwrap();

        let boundary = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(boundary.allowed, "exactly 24 hours old must reset");
        assert_eq!(boundary.used_today, 1);

        sqlx::query(
            "UPDATE fetch_budget SET used_today = 5, window_started_at = $1 WHERE source_key = 'RRL'",
        )
        .bind(at(-24 * 3600 + 1))
        .execute(&pool)
        .await
        .unwrap();

        let short = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(!short.allowed, "one second short must stay exhausted");
        assert_eq!(short.used_today, 5);
        assert_eq!(short.next_allowed_at, Some(at(1)));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn old_window_resets_usage(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 5, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();
        reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        sqlx::query(
            "UPDATE fetch_budget SET used_today = 5, window_started_at = $1 WHERE source_key = 'RRL'",
        )
        .bind(at(-25 * 3600))
        .execute(&pool)
        .await
        .unwrap();

        let reservation = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(reservation.allowed, "a 25-hour-old window resets");
        assert_eq!(reservation.used_today, 1);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn utc_day_budget_resets_at_midnight_and_discards_the_old_gate(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 2, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();

        let day1_evening = at(20 * 3600);
        let first = reserve_daily_budget(&pool, "RRL", day1_evening)
            .await
            .unwrap();
        assert!(first.allowed);
        let second = reserve_daily_budget(&pool, "RRL", day1_evening + Duration::hours(1))
            .await
            .unwrap();
        assert!(second.allowed);

        let exhausted = reserve_daily_budget(&pool, "RRL", day1_evening + Duration::hours(2))
            .await
            .unwrap();
        assert!(!exhausted.allowed);
        assert_eq!(exhausted.used_today, 2);
        assert_eq!(
            exhausted.next_allowed_at,
            Some(Utc.with_ymd_and_hms(2026, 1, 2, 0, 5, 0).single().unwrap())
        );

        let after_midnight = reserve_daily_budget(&pool, "RRL", at(24 * 3600 + 6 * 60))
            .await
            .unwrap();
        assert!(after_midnight.allowed, "the new UTC day must reset");
        assert_eq!(after_midnight.used_today, 1);
    }
}
