//! One manual-worker run: source policy, single-flight lock, claim, record.

use std::future::Future;
use std::time::Duration;

use anyhow::{Result, bail};
use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::heartbeat::{HeartbeatStatus, RunStats, record_run, upsert_heartbeat};
use crate::manual::{claim_next, mark_failed, mark_succeeded};
use crate::sources::repeaterbook;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerSource {
    RepeaterBook,
    RadioId,
    UkeHotspots,
    UkeDab,
    UkeDvb,
    OsmOverpass,
    OurAirports,
    OpenAip,
    Pzk,
    BrandmeisterTalkgroups,
    BtsMatcher,
    Allstar,
    M17,
    Celestrak,
    Satnogs,
    UkeSiibBroadband,
    UkeTelecomOperators,
    UkeUnlicensedEquipment,
    UkeNumbering,
    LorawanGateways,
    NoaaSwpc,
    GiosAirQuality,
    Sipam,
    EmodnetBathymetry,
    EmodnetHabitats,
    EmodnetHa,
    EmodnetCables,
    OsmNetworkRoutes,
    Atlas,
    OpenCellId,
    GeonamesCities,
    PeeringDb,
    CloudflareRadar,
    WorldBankBandwidth,
    NetworkHistorySnapshot,
}

impl WorkerSource {
    pub fn worker_name(self) -> &'static str {
        match self {
            Self::RepeaterBook => "repeaterbook",
            Self::RadioId => "radioid",
            Self::UkeHotspots => "uke-hotspots-worker",
            Self::UkeDab => "uke-dab-worker",
            Self::UkeDvb => "uke-dvb-worker",
            Self::OsmOverpass => "osm-overpass-worker",
            Self::OurAirports => "ourairports-worker",
            Self::OpenAip => "openaip-worker",
            Self::Pzk => "pzk-repeaters",
            Self::BrandmeisterTalkgroups => "brandmeister-talkgroups",
            Self::BtsMatcher => "bts-matcher",
            Self::Allstar => "allstar-nodes",
            Self::M17 => "m17-reflectors",
            Self::Celestrak => "celestrak-worker",
            Self::Satnogs => "satnogs-worker",
            Self::UkeSiibBroadband => "uke-siib-broadband-worker",
            Self::UkeTelecomOperators => "uke-telecom-operators-worker",
            Self::UkeUnlicensedEquipment => "uke-unlicensed-equipment-worker",
            Self::UkeNumbering => "uke-numbering-worker",
            Self::LorawanGateways => "lorawan-gateways",
            Self::NoaaSwpc => "noaa-swpc-worker",
            Self::GiosAirQuality => "gios-air-quality",
            Self::Sipam => "sipam-maritime",
            Self::EmodnetBathymetry => "emodnet-bathymetry",
            Self::EmodnetHabitats => "emodnet-seabed-habitats",
            Self::EmodnetHa => "emodnet-human-activities",
            Self::EmodnetCables => "emodnet-ha-cables",
            Self::OsmNetworkRoutes => "osm-network-routes",
            Self::Atlas => "c13-atlas",
            Self::OpenCellId => "opencellid",
            Self::GeonamesCities => "geonames-cities-europe",
            Self::PeeringDb => "c13-peeringdb",
            Self::CloudflareRadar => "cloudflare-radar",
            Self::WorldBankBandwidth => "worldbank-bandwidth",
            Self::NetworkHistorySnapshot => "network-history-snapshot",
        }
    }

    pub fn source_key(self) -> &'static str {
        match self {
            Self::RepeaterBook => "REPEATERBOOK",
            Self::RadioId => "RADIOID",
            Self::UkeHotspots => "UKE_HOTSPOTS",
            Self::UkeDab => "UKE_DAB",
            Self::UkeDvb => "UKE_DVB",
            Self::OsmOverpass => "OSM",
            Self::OurAirports => "OURAIRPORTS",
            Self::OpenAip => "OPENAIP",
            Self::Pzk => "PZK",
            Self::BrandmeisterTalkgroups => "BRANDMEISTER_TALKGROUPS",
            Self::BtsMatcher => "BTS_MATCH",
            Self::Allstar => "ALLSTAR",
            Self::M17 => "M17",
            Self::Celestrak => "CELESTRAK",
            Self::Satnogs => "SATNOGS",
            Self::UkeSiibBroadband => "UKE_SIIB_BROADBAND",
            Self::UkeTelecomOperators => "UKE_TELECOM_OPERATORS",
            Self::UkeUnlicensedEquipment => "UKE_UNLICENSED_EQUIPMENT",
            Self::UkeNumbering => "UKE_NUMBERING",
            Self::LorawanGateways => "LORAWAN",
            Self::NoaaSwpc => "NOAA_SWPC",
            Self::GiosAirQuality => "GIOS",
            Self::Sipam => "SIPAM",
            Self::EmodnetBathymetry => "EMODNET_BATHY",
            Self::EmodnetHabitats => "EMODNET_HABITATS",
            Self::EmodnetHa => "EMODNET_HA",
            Self::EmodnetCables => "EMODNET_HA",
            Self::OsmNetworkRoutes => "OSM",
            Self::Atlas => "RIPE_ATLAS",
            Self::OpenCellId => "OPENCELLID",
            Self::GeonamesCities => "GEONAMES",
            Self::PeeringDb => "PEERINGDB",
            Self::CloudflareRadar => "CLOUDFLARE_RADAR",
            Self::WorldBankBandwidth => "WORLD_BANK_BANDWIDTH",
            // DB-only worker: `worker_catalog.source_key` is NULL and each
            // history row carries the originating entity source key.
            Self::NetworkHistorySnapshot => "",
        }
    }

    pub fn interval(self) -> Duration {
        match self {
            Self::RepeaterBook => Duration::from_secs(300),
            Self::RadioId => Duration::from_secs(86_400),
            Self::UkeHotspots => Duration::from_secs(2_592_000),
            Self::UkeDab => Duration::from_secs(2_592_000),
            Self::UkeDvb => Duration::from_secs(2_592_000),
            Self::OsmOverpass => Duration::from_secs(604_800),
            Self::OurAirports => Duration::from_secs(86_400),
            Self::OpenAip => Duration::from_secs(86_400),
            Self::Pzk => Duration::from_secs(86_400),
            Self::BrandmeisterTalkgroups => Duration::from_secs(604_800),
            Self::BtsMatcher => Duration::from_secs(3_600),
            Self::Allstar => Duration::from_secs(21_600),
            Self::M17 => Duration::from_secs(86_400),
            Self::Celestrak => Duration::from_secs(21_600),
            Self::Satnogs => Duration::from_secs(86_400),
            Self::UkeSiibBroadband => Duration::from_secs(31_536_000),
            Self::UkeTelecomOperators => Duration::from_secs(604_800),
            Self::UkeUnlicensedEquipment => Duration::from_secs(2_592_000),
            Self::UkeNumbering => Duration::from_secs(604_800),
            Self::LorawanGateways => Duration::from_secs(10_800),
            Self::NoaaSwpc => Duration::from_secs(300),
            Self::GiosAirQuality => Duration::from_secs(3_600),
            Self::Sipam => Duration::from_secs(2_592_000),
            Self::EmodnetBathymetry | Self::EmodnetHabitats => Duration::from_secs(7_776_000),
            Self::EmodnetHa => Duration::from_secs(604_800),
            Self::EmodnetCables => Duration::from_secs(604_800),
            Self::OsmNetworkRoutes => Duration::from_secs(604_800),
            Self::Atlas => Duration::from_secs(86_400),
            Self::OpenCellId => Duration::from_secs(86_400),
            Self::GeonamesCities => Duration::from_secs(604_800),
            Self::PeeringDb => Duration::from_secs(86_400),
            Self::CloudflareRadar => Duration::from_secs(86_400),
            Self::WorldBankBandwidth => Duration::from_secs(604_800),
            Self::NetworkHistorySnapshot => Duration::from_secs(86_400),
        }
    }

    /// Delay before the next attempt after a failed run. The archival B5
    /// source is fetched yearly on success, but transient failures must not
    /// wait a year; OSM, LoRaWAN, PZK, BrandMeister talkgroups, the derived BTS
    /// matcher, AllStar, M17, SIPAM, the three EMODnet maritime sources, RIPE
    /// Atlas, and OpenCelliD retry hourly, and every other source keeps its
    /// normal interval.
    pub fn retry_interval(self) -> Duration {
        match self {
            Self::UkeSiibBroadband
            | Self::OsmOverpass
            | Self::LorawanGateways
            | Self::Pzk
            | Self::BrandmeisterTalkgroups
            | Self::BtsMatcher
            | Self::Allstar
            | Self::M17
            | Self::Sipam
            | Self::EmodnetBathymetry
            | Self::EmodnetHabitats
            | Self::EmodnetHa
            | Self::EmodnetCables
            | Self::OsmNetworkRoutes
            | Self::Atlas
            | Self::OpenCellId
            | Self::GeonamesCities
            | Self::PeeringDb
            | Self::CloudflareRadar
            | Self::WorldBankBandwidth
            | Self::NetworkHistorySnapshot => Duration::from_secs(3_600),
            Self::UkeDab | Self::UkeDvb => Duration::from_secs(86_400),
            _ => self.interval(),
        }
    }

    /// Delay before the next attempt for a completed run. Skipped runs (for
    /// example a future fetch-budget gate) and errors retry on the short
    /// interval; successful runs wait for the normal source cadence.
    pub fn wait_after(self, result: &Result<Option<RunStats>>) -> Duration {
        match result {
            Ok(Some(stats)) if stats.skipped => self.retry_interval(),
            Err(_) => self.retry_interval(),
            _ => self.interval(),
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct SourcePolicy {
    pub enabled: bool,
    pub license_status: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub bulk_source_url: Option<String>,
}

pub async fn load_policy(pool: &PgPool, source_key: &str) -> Result<SourcePolicy> {
    sqlx::query_as::<_, SourcePolicy>(
        "SELECT enabled, license_status, license, attribution, bulk_source_url
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| anyhow::anyhow!("unknown source {source_key}"))
}

/// Run one claim/process cycle. The adapter is filled in by the next task; until
/// then a claimed row is failed explicitly instead of being left PARSING.
pub async fn run_once(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
) -> Result<Option<RunStats>> {
    run_once_at(pool, store, source, Utc::now()).await
}

/// Runs one cycle with an injected clock. Tests pin the warehouse/validity and
/// fetch-budget timestamps; production uses [`run_once`].
pub async fn run_once_at(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
    now: DateTime<Utc>,
) -> Result<Option<RunStats>> {
    let started_at = now;
    let result = run_inner(pool, store, source, now).await;

    let (status, stats, error) = match &result {
        Ok(Some(stats)) if stats.skipped => (
            HeartbeatStatus::Degraded,
            *stats,
            Some("fetch skipped by source budget".to_string()),
        ),
        Ok(Some(stats)) => (HeartbeatStatus::Ok, *stats, None),
        Ok(None) => (HeartbeatStatus::Ok, RunStats::default(), None),
        Err(error) => (
            HeartbeatStatus::Failed,
            RunStats::default(),
            Some(error.to_string()),
        ),
    };

    upsert_heartbeat(
        pool,
        source.worker_name(),
        status,
        source.interval(),
        stats,
        error.as_deref(),
    )
    .await?;
    // `now` is injectable so tests can pin validity/budget timestamps. The
    // run duration must still use the real clock; otherwise production rows
    // always record a zero-length run.
    let finished_at = Utc::now().max(now);
    record_run(
        pool,
        source.worker_name(),
        started_at,
        finished_at,
        status,
        stats,
        error.as_deref(),
    )
    .await?;

    if source != WorkerSource::NetworkHistorySnapshot
        && let Err(error) = &result
        && let Err(freshness_error) = mark_source_failure(pool, source.source_key(), error).await
    {
        tracing::error!(%freshness_error, "source freshness failure write failed");
    }

    result
}

async fn run_inner(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
    now: DateTime<Utc>,
) -> Result<Option<RunStats>> {
    if source == WorkerSource::NetworkHistorySnapshot {
        let retention_days = crate::network_history::history_retention_days()?;
        let outcome = with_source_lock(pool, source.worker_name(), async {
            crate::network_history::run_history_snapshot(pool, now, retention_days)
                .await
                .map(Some)
        })
        .await?;
        return Ok(outcome.flatten());
    }
    let policy = load_policy(pool, source.source_key()).await?;
    let gated_inside_worker = matches!(
        source,
        WorkerSource::OsmNetworkRoutes
            | WorkerSource::EmodnetCables
            | WorkerSource::CloudflareRadar
            | WorkerSource::WorldBankBandwidth
    );
    if !gated_inside_worker {
        if !policy.enabled {
            bail!("source {} is disabled", source.source_key());
        }
        if policy.license_status != "approved" {
            bail!(
                "source {} is not approved (license {})",
                source.source_key(),
                policy.license_status
            );
        }
    }

    let outcome = with_source_lock(pool, source.source_key(), async {
        match source {
            WorkerSource::RepeaterBook => {
                let Some(claimed) = claim_next(pool, source.source_key()).await? else {
                    return Ok(None);
                };

                let result = process_claimed(pool, store, source, &claimed, &policy).await;
                if let Err(error) = &result
                    && let Err(mark_error) = mark_failed(pool, claimed.id, &error.to_string()).await
                {
                    tracing::error!(
                        %mark_error,
                        import_id = claimed.id,
                        "manual import failure state could not be written"
                    );
                }
                result
            }
            WorkerSource::RadioId => crate::sources::radioid::run(pool, &policy).await,
            WorkerSource::UkeHotspots => crate::sources::uke_hotspots::run(pool, &policy).await,
            WorkerSource::UkeDab => crate::sources::uke_dab::run_at(pool, &policy, now).await,
            WorkerSource::UkeDvb => crate::sources::uke_dvb::run_at(pool, &policy, now).await,
            WorkerSource::OsmOverpass => crate::sources::osm_overpass::run(pool, &policy).await,
            WorkerSource::OurAirports => crate::sources::ourairports::run(pool, &policy).await,
            WorkerSource::OpenAip => crate::sources::openaip::run(pool, &policy).await,
            WorkerSource::Pzk => crate::sources::pzk::run(pool, &policy).await,
            WorkerSource::BrandmeisterTalkgroups => {
                crate::sources::brandmeister_talkgroups::run(pool, &policy).await
            }
            WorkerSource::BtsMatcher => crate::sources::bts_matcher::run(pool, &policy).await,
            WorkerSource::Allstar => crate::sources::allstar::run(pool, &policy).await,
            WorkerSource::M17 => crate::sources::m17::run(pool, &policy).await,
            WorkerSource::Celestrak => crate::sources::celestrak::run(pool, &policy).await,
            WorkerSource::Satnogs => crate::sources::satnogs::run(pool, &policy).await,
            WorkerSource::UkeSiibBroadband => {
                crate::sources::uke_siib_broadband::run(pool, &policy).await
            }
            WorkerSource::UkeTelecomOperators => {
                crate::sources::uke_telecom_operators::run(pool, &policy).await
            }
            WorkerSource::UkeUnlicensedEquipment => {
                crate::sources::uke_unlicensed_equipment::run(pool, &policy).await
            }
            WorkerSource::UkeNumbering => crate::sources::uke_numbering::run(pool, &policy).await,
            WorkerSource::LorawanGateways => crate::sources::lorawan::run(pool, &policy).await,
            WorkerSource::NoaaSwpc => crate::sources::noaa_swpc::run(pool, &policy).await,
            WorkerSource::GiosAirQuality => {
                crate::sources::gios_air_quality::run(pool, &policy).await
            }
            WorkerSource::Sipam => crate::sources::sipam::run(pool, &policy).await,
            WorkerSource::EmodnetBathymetry => {
                crate::sources::emodnet_bathymetry::run(pool, &policy).await
            }
            WorkerSource::EmodnetHabitats => {
                crate::sources::emodnet_habitats::run(pool, &policy).await
            }
            WorkerSource::EmodnetHa => crate::sources::emodnet_ha::run(pool, &policy).await,
            WorkerSource::EmodnetCables => crate::sources::emodnet_cables::run(pool, &policy).await,
            WorkerSource::OsmNetworkRoutes => {
                crate::sources::osm_network_routes::run(pool, &policy).await
            }
            WorkerSource::Atlas => crate::sources::atlas::run(pool, &policy).await,
            WorkerSource::OpenCellId => crate::sources::opencellid::run(pool, &policy).await,
            WorkerSource::GeonamesCities => crate::sources::geonames::run(pool, &policy).await,
            WorkerSource::PeeringDb => crate::sources::peeringdb::run(pool, &policy).await,
            WorkerSource::CloudflareRadar => crate::cloudflare_radar::run(pool, &policy).await,
            WorkerSource::WorldBankBandwidth => {
                crate::sources::worldbank_bandwidth::run(pool, &policy).await
            }
            WorkerSource::NetworkHistorySnapshot => {
                unreachable!("network-history-snapshot is handled before policy load")
            }
        }
    })
    .await?;

    Ok(outcome.flatten())
}

async fn process_claimed(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
    claimed: &crate::manual::ClaimedImport,
    policy: &SourcePolicy,
) -> Result<Option<RunStats>> {
    let bytes = store.get(&claimed.storage_key).await.map_err(|error| {
        tracing::error!(%error, import_id = claimed.id, "manual object read failed");
        anyhow::anyhow!("could not read the uploaded file")
    })?;

    if source != WorkerSource::RepeaterBook {
        anyhow::bail!("unsupported manual worker source");
    }
    let report = repeaterbook::parse(&bytes, &claimed.filename)?;
    if report.repeaters.is_empty() {
        anyhow::bail!("no valid repeater rows in the upload");
    }
    let license = policy
        .license
        .as_deref()
        .unwrap_or("RepeaterBook terms (non-commercial)");
    let attribution = policy.attribution.as_deref().unwrap_or("RepeaterBook");
    let stats = repeaterbook::upsert(pool, &report.repeaters, license, attribution).await?;
    mark_succeeded(pool, claimed.id).await?;
    if let Err(error) = mark_source_success(pool, source.source_key(), &claimed.storage_key).await {
        tracing::error!(%error, "source freshness success write failed");
    }
    Ok(Some(stats))
}

async fn mark_source_success(pool: &PgPool, source_key: &str, snapshot_key: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale,
              last_snapshot_key)
         SELECT key, now(), now(), NULL, false, $2
         FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = now(),
             last_attempt_at = now(),
             last_error = NULL,
             stale = false,
             last_snapshot_key = EXCLUDED.last_snapshot_key",
    )
    .bind(source_key)
    .bind(snapshot_key)
    .execute(pool)
    .await?;
    Ok(())
}

async fn mark_source_failure(pool: &PgPool, source_key: &str, error: &anyhow::Error) -> Result<()> {
    let message: String = error.to_string().chars().take(2000).collect();
    sqlx::query(
        "INSERT INTO source_freshness (source_key, last_attempt_at, last_error)
         SELECT key, now(), $2 FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_attempt_at = now(),
             last_error = EXCLUDED.last_error",
    )
    .bind(source_key)
    .bind(message)
    .execute(pool)
    .await?;
    Ok(())
}

async fn with_source_lock<F, T>(pool: &PgPool, source_key: &str, operation: F) -> Result<Option<T>>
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

    #[test]
    fn broadband_retries_hourly_and_other_sources_keep_their_interval() {
        assert_eq!(
            WorkerSource::UkeSiibBroadband.interval(),
            Duration::from_secs(31_536_000)
        );
        assert_eq!(
            WorkerSource::UkeSiibBroadband.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.interval(),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.interval(),
            Duration::from_secs(10_800)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.retry_interval(),
            Duration::from_secs(3_600)
        );

        for source in [
            WorkerSource::RepeaterBook,
            WorkerSource::RadioId,
            WorkerSource::UkeHotspots,
            WorkerSource::OurAirports,
            WorkerSource::OpenAip,
            WorkerSource::Celestrak,
            WorkerSource::Satnogs,
            WorkerSource::UkeTelecomOperators,
            WorkerSource::UkeUnlicensedEquipment,
            WorkerSource::UkeNumbering,
            WorkerSource::NoaaSwpc,
            WorkerSource::GiosAirQuality,
        ] {
            assert_eq!(source.retry_interval(), source.interval());
        }
    }

    #[test]
    fn pzk_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::Pzk.worker_name(), "pzk-repeaters");
        assert_eq!(WorkerSource::Pzk.source_key(), "PZK");
        assert_eq!(WorkerSource::Pzk.interval(), Duration::from_secs(86_400));
        assert_eq!(
            WorkerSource::Pzk.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Pzk.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Pzk.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Pzk.wait_after(&success()),
            Duration::from_secs(86_400)
        );
    }

    #[test]
    fn brandmeister_talkgroups_map_to_the_seeded_worker_and_retry_hourly() {
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.worker_name(),
            "brandmeister-talkgroups"
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.source_key(),
            "BRANDMEISTER_TALKGROUPS"
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.interval(),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BrandmeisterTalkgroups.wait_after(&success()),
            Duration::from_secs(604_800)
        );
    }

    #[test]
    fn bts_matcher_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::BtsMatcher.worker_name(), "bts-matcher");
        assert_eq!(WorkerSource::BtsMatcher.source_key(), "BTS_MATCH");
        assert_eq!(
            WorkerSource::BtsMatcher.interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BtsMatcher.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BtsMatcher.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BtsMatcher.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::BtsMatcher.wait_after(&success()),
            Duration::from_secs(3_600)
        );
    }

    #[test]
    fn allstar_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::Allstar.worker_name(), "allstar-nodes");
        assert_eq!(WorkerSource::Allstar.source_key(), "ALLSTAR");
        assert_eq!(
            WorkerSource::Allstar.interval(),
            Duration::from_secs(21_600)
        );
        assert_eq!(
            WorkerSource::Allstar.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Allstar.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Allstar.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Allstar.wait_after(&success()),
            Duration::from_secs(21_600)
        );
    }

    #[test]
    fn m17_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::M17.worker_name(), "m17-reflectors");
        assert_eq!(WorkerSource::M17.source_key(), "M17");
        assert_eq!(WorkerSource::M17.interval(), Duration::from_secs(86_400));
        assert_eq!(
            WorkerSource::M17.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::M17.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::M17.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::M17.wait_after(&success()),
            Duration::from_secs(86_400)
        );
    }

    #[test]
    fn sipam_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::Sipam.worker_name(), "sipam-maritime");
        assert_eq!(WorkerSource::Sipam.source_key(), "SIPAM");
        assert_eq!(
            WorkerSource::Sipam.interval(),
            Duration::from_secs(2_592_000)
        );
        assert_eq!(
            WorkerSource::Sipam.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Sipam.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Sipam.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Sipam.wait_after(&success()),
            Duration::from_secs(2_592_000)
        );
    }

    #[test]
    fn emodnet_bathymetry_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(
            WorkerSource::EmodnetBathymetry.worker_name(),
            "emodnet-bathymetry"
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.source_key(),
            "EMODNET_BATHY"
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.interval(),
            Duration::from_secs(7_776_000)
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetBathymetry.wait_after(&success()),
            Duration::from_secs(7_776_000)
        );
    }

    #[test]
    fn emodnet_habitats_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(
            WorkerSource::EmodnetHabitats.worker_name(),
            "emodnet-seabed-habitats"
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.source_key(),
            "EMODNET_HABITATS"
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.interval(),
            Duration::from_secs(7_776_000)
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetHabitats.wait_after(&success()),
            Duration::from_secs(7_776_000)
        );
    }

    #[test]
    fn osm_network_routes_and_emodnet_cables_map_to_seeded_workers() {
        assert_eq!(
            WorkerSource::OsmNetworkRoutes.worker_name(),
            "osm-network-routes"
        );
        assert_eq!(WorkerSource::OsmNetworkRoutes.source_key(), "OSM");
        assert_eq!(
            WorkerSource::OsmNetworkRoutes.interval(),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::OsmNetworkRoutes.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OsmNetworkRoutes.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OsmNetworkRoutes.wait_after(&success()),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::EmodnetCables.worker_name(),
            "emodnet-ha-cables"
        );
        assert_eq!(WorkerSource::EmodnetCables.source_key(), "EMODNET_HA");
        assert_eq!(
            WorkerSource::EmodnetCables.interval(),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::EmodnetCables.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetCables.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::EmodnetCables.wait_after(&success()),
            Duration::from_secs(604_800)
        );
    }

    #[test]
    fn atlas_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::Atlas.worker_name(), "c13-atlas");
        assert_eq!(WorkerSource::Atlas.source_key(), "RIPE_ATLAS");
        assert_eq!(WorkerSource::Atlas.interval(), Duration::from_secs(86_400));
        assert_eq!(
            WorkerSource::Atlas.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Atlas.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Atlas.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::Atlas.wait_after(&success()),
            Duration::from_secs(86_400)
        );
    }

    #[test]
    fn opencellid_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(WorkerSource::OpenCellId.worker_name(), "opencellid");
        assert_eq!(WorkerSource::OpenCellId.source_key(), "OPENCELLID");
        assert_eq!(
            WorkerSource::OpenCellId.interval(),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::OpenCellId.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OpenCellId.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OpenCellId.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OpenCellId.wait_after(&success()),
            Duration::from_secs(86_400)
        );
    }

    #[test]
    fn noaa_swpc_maps_to_the_seeded_worker_and_retries_every_five_minutes() {
        assert_eq!(WorkerSource::NoaaSwpc.worker_name(), "noaa-swpc-worker");
        assert_eq!(WorkerSource::NoaaSwpc.source_key(), "NOAA_SWPC");
        assert_eq!(WorkerSource::NoaaSwpc.interval(), Duration::from_secs(300));
        assert_eq!(
            WorkerSource::NoaaSwpc.retry_interval(),
            Duration::from_secs(300)
        );
        assert_eq!(
            WorkerSource::NoaaSwpc.wait_after(&skipped()),
            Duration::from_secs(300)
        );
        assert_eq!(
            WorkerSource::NoaaSwpc.wait_after(&failure()),
            Duration::from_secs(300)
        );
        assert_eq!(
            WorkerSource::NoaaSwpc.wait_after(&success()),
            Duration::from_secs(300)
        );
    }

    #[test]
    fn lorawan_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(
            WorkerSource::LorawanGateways.worker_name(),
            "lorawan-gateways"
        );
        assert_eq!(WorkerSource::LorawanGateways.source_key(), "LORAWAN");
        assert_eq!(
            WorkerSource::LorawanGateways.interval(),
            Duration::from_secs(10_800)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::LorawanGateways.wait_after(&success()),
            Duration::from_secs(10_800)
        );
    }

    #[test]
    fn gios_maps_to_the_seeded_worker_and_retries_hourly() {
        assert_eq!(
            WorkerSource::GiosAirQuality.worker_name(),
            "gios-air-quality"
        );
        assert_eq!(WorkerSource::GiosAirQuality.source_key(), "GIOS");
        assert_eq!(
            WorkerSource::GiosAirQuality.interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::GiosAirQuality.retry_interval(),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::GiosAirQuality.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::GiosAirQuality.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::GiosAirQuality.wait_after(&success()),
            Duration::from_secs(3_600)
        );
    }

    #[test]
    fn uke_dab_maps_to_the_seeded_worker_and_retries_daily() {
        assert_eq!(WorkerSource::UkeDab.worker_name(), "uke-dab-worker");
        assert_eq!(WorkerSource::UkeDab.source_key(), "UKE_DAB");
        assert_eq!(
            WorkerSource::UkeDab.interval(),
            Duration::from_secs(2_592_000)
        );
        assert_eq!(
            WorkerSource::UkeDab.retry_interval(),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDab.wait_after(&skipped()),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDab.wait_after(&failure()),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDab.wait_after(&success()),
            Duration::from_secs(2_592_000)
        );
    }

    #[test]
    fn uke_dvb_maps_to_the_seeded_worker_and_retries_daily() {
        assert_eq!(WorkerSource::UkeDvb.worker_name(), "uke-dvb-worker");
        assert_eq!(WorkerSource::UkeDvb.source_key(), "UKE_DVB");
        assert_eq!(
            WorkerSource::UkeDvb.interval(),
            Duration::from_secs(2_592_000)
        );
        assert_eq!(
            WorkerSource::UkeDvb.retry_interval(),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDvb.wait_after(&skipped()),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDvb.wait_after(&failure()),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::UkeDvb.wait_after(&success()),
            Duration::from_secs(2_592_000)
        );
    }

    fn success() -> Result<Option<RunStats>> {
        Ok(Some(RunStats {
            seen: 1,
            changed: 1,
            skipped: false,
        }))
    }

    fn skipped() -> Result<Option<RunStats>> {
        Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }))
    }

    fn failure() -> Result<Option<RunStats>> {
        Err(anyhow::anyhow!("mock failure"))
    }

    #[test]
    fn wait_after_retries_hourly_for_skips_and_errors() {
        assert_eq!(
            WorkerSource::UkeSiibBroadband.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::UkeSiibBroadband.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::UkeSiibBroadband.wait_after(&success()),
            Duration::from_secs(31_536_000)
        );
        assert_eq!(
            WorkerSource::UkeSiibBroadband.wait_after(&Ok(None)),
            Duration::from_secs(31_536_000)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.wait_after(&skipped()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.wait_after(&failure()),
            Duration::from_secs(3_600)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.wait_after(&success()),
            Duration::from_secs(604_800)
        );
        assert_eq!(
            WorkerSource::OsmOverpass.wait_after(&Ok(None)),
            Duration::from_secs(604_800)
        );
    }

    #[test]
    fn wait_after_keeps_normal_intervals_for_other_sources() {
        assert_eq!(
            WorkerSource::RadioId.wait_after(&skipped()),
            Duration::from_secs(86_400)
        );
        assert_eq!(
            WorkerSource::RadioId.wait_after(&success()),
            Duration::from_secs(86_400)
        );
    }
}
