use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::domain::otp::{HOUR_SECS, HOURLY_LIMIT, MAX_ATTEMPTS, SendHistory, check_send_allowed};

/// One lock per email address for the rest of the transaction: two requests for the same
/// address queue, so the limits below cannot be passed by asking at the same moment.
const LOCK_EMAIL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))";
const RECENT: &str = "SELECT created_at FROM otp_codes \
    WHERE email = $1 AND mail_failed_at IS NULL AND created_at > $2 \
    ORDER BY created_at DESC LIMIT $3";
const INSERT: &str = "INSERT INTO otp_codes \
    (challenge_id, email, locale, code_hmac, created_at, expires_at, account_type) \
    VALUES ($1, $2, $3, $4, $5, $6, $7)";
const CLAIM_TRY: &str = "UPDATE otp_codes SET attempts = attempts + 1 \
    WHERE challenge_id = $1 AND consumed_at IS NULL AND canceled_at IS NULL \
      AND attempts < 5 AND expires_at > $2 \
    RETURNING email, locale, code_hmac, attempts, account_type";
const LOOKUP: &str = "SELECT consumed_at, canceled_at, mail_failed_at, attempts, expires_at \
    FROM otp_codes WHERE challenge_id = $1";
const CANCEL: &str =
    "UPDATE otp_codes SET canceled_at = $2 WHERE challenge_id = $1 AND canceled_at IS NULL";
const CANCEL_MAIL_FAILED: &str = "UPDATE otp_codes SET canceled_at = $2, mail_failed_at = $2 \
    WHERE challenge_id = $1 AND consumed_at IS NULL";
const CONSUME: &str =
    "UPDATE otp_codes SET consumed_at = $2 WHERE challenge_id = $1 AND consumed_at IS NULL";

pub struct NewChallenge<'a> {
    pub id: Uuid,
    pub email: &'a str,
    pub locale: &'a str,
    pub account_type: &'a str,
    pub code_hmac: &'a [u8],
    pub now: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CreateOutcome {
    Created,
    RateLimited { retry_after_secs: u64 },
}

/// Applies the send limits and, if allowed, stores the challenge, all in one transaction.
/// It never reads or writes `users`.
pub async fn create_challenge(
    pool: &PgPool,
    challenge: &NewChallenge<'_>,
) -> Result<CreateOutcome, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query(LOCK_EMAIL)
        .bind(challenge.email)
        .execute(&mut *transaction)
        .await?;
    let since = challenge.now - Duration::seconds(HOUR_SECS);
    let recent: Vec<OffsetDateTime> = sqlx::query_scalar(RECENT)
        .bind(challenge.email)
        .bind(since)
        .bind(HOURLY_LIMIT)
        .fetch_all(&mut *transaction)
        .await?;
    let age = |at: &OffsetDateTime| (challenge.now - *at).whole_seconds().max(0);
    let history = SendHistory {
        newest_age_secs: recent.first().map(age),
        count_last_hour: i64::try_from(recent.len()).unwrap_or(HOURLY_LIMIT),
        limit_marker_age_secs: recent
            .get(usize::try_from(HOURLY_LIMIT - 1).unwrap_or(0))
            .map(age),
    };
    if let Err(seconds) = check_send_allowed(&history) {
        transaction.rollback().await?;
        return Ok(CreateOutcome::RateLimited {
            retry_after_secs: u64::try_from(seconds).unwrap_or(1),
        });
    }
    sqlx::query(INSERT)
        .bind(challenge.id)
        .bind(challenge.email)
        .bind(challenge.locale)
        .bind(challenge.code_hmac)
        .bind(challenge.now)
        .bind(challenge.expires_at)
        .bind(challenge.account_type)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(CreateOutcome::Created)
}

/// The mail was not sent: the challenge is canceled and does not count in the hourly limit.
pub async fn cancel_after_mail_failure(
    pool: &PgPool,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(CANCEL_MAIL_FAILED)
        .bind(id)
        .bind(now)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
pub struct ClaimedTry {
    pub email: String,
    pub locale: String,
    pub code_hmac: Vec<u8>,
    pub attempts: i32,
    pub account_type: String,
}

#[derive(Debug)]
pub enum Claim {
    /// One try was counted; the caller now compares the code.
    Counted(ClaimedTry),
    Unknown,
    AlreadyUsed,
    Locked,
    Expired,
}

#[derive(sqlx::FromRow)]
struct Lookup {
    consumed_at: Option<OffsetDateTime>,
    canceled_at: Option<OffsetDateTime>,
    mail_failed_at: Option<OffsetDateTime>,
    attempts: i32,
    expires_at: OffsetDateTime,
}

/// One atomic statement counts a try. Of any number of parallel tries at most
/// `MAX_ATTEMPTS - attempts` are counted; the others learn why not.
pub async fn claim_try(pool: &PgPool, id: Uuid, now: OffsetDateTime) -> Result<Claim, sqlx::Error> {
    let counted: Option<ClaimedTry> = sqlx::query_as(CLAIM_TRY)
        .bind(id)
        .bind(now)
        .fetch_optional(pool)
        .await?;
    if let Some(counted) = counted {
        return Ok(Claim::Counted(counted));
    }
    let lookup: Option<Lookup> = sqlx::query_as(LOOKUP).bind(id).fetch_optional(pool).await?;
    Ok(match lookup {
        None => Claim::Unknown,
        Some(row) if row.mail_failed_at.is_some() => Claim::Unknown,
        Some(row) if row.consumed_at.is_some() => Claim::AlreadyUsed,
        Some(row) if row.canceled_at.is_some() || row.attempts >= MAX_ATTEMPTS => Claim::Locked,
        Some(row) if row.expires_at <= now => Claim::Expired,
        Some(_) => Claim::Unknown,
    })
}

/// The last allowed try failed.
pub async fn cancel(pool: &PgPool, id: Uuid, now: OffsetDateTime) -> Result<(), sqlx::Error> {
    sqlx::query(CANCEL).bind(id).bind(now).execute(pool).await?;
    Ok(())
}

/// Takes the code for good. Of two parallel right codes exactly one gets `true`; a rollback of
/// the transaction gives the code back.
pub async fn consume(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(CONSUME)
        .bind(id)
        .bind(now)
        .execute(&mut **transaction)
        .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn count_for_email(
    connection: &mut PgConnection,
    email: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM otp_codes WHERE email = $1")
        .bind(email)
        .fetch_one(connection)
        .await
}
