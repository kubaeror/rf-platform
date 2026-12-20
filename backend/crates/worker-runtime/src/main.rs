//! One deployable manual worker, selected by `--source`/`WORKER_SOURCE`.

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;
use worker_runtime::{WorkerSource, run_once};

#[derive(Debug, Parser)]
#[command(name = "worker-runtime", version, about = "RF platform manual worker")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Run(RunArgs),
}

#[derive(Debug, Args)]
struct RunArgs {
    #[arg(long, env = "WORKER_SOURCE", default_value = "repeaterbook")]
    source: String,
    #[arg(long)]
    once: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let Command::Run(args) = cli.command;
    let source = parse_source(&args.source)?;

    let database_url =
        std::env::var("DATABASE_URL").context("DATABASE_URL must be set for worker-runtime")?;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await?;
    let store = blob_store::ManualImportStore::from_env()?;

    loop {
        let result = run_once(&pool, &store, source).await;

        match &result {
            Ok(Some(stats)) => tracing::info!(
                worker = source.worker_name(),
                seen = stats.seen,
                changed = stats.changed,
                "manual worker run complete"
            ),
            Ok(None) => {
                tracing::info!(worker = source.worker_name(), "manual worker inbox empty");
            }
            Err(error) => {
                tracing::error!(worker = source.worker_name(), %error, "manual worker run failed");
            }
        }

        if args.once {
            return result.map(|_| ());
        }
        tokio::time::sleep(source.wait_after(&result)).await;
    }
}

fn parse_source(raw: &str) -> Result<WorkerSource> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "repeaterbook" => Ok(WorkerSource::RepeaterBook),
        "radioid" => Ok(WorkerSource::RadioId),
        "uke-hotspots" => Ok(WorkerSource::UkeHotspots),
        "uke-dab" => Ok(WorkerSource::UkeDab),
        "uke-dvb" => Ok(WorkerSource::UkeDvb),
        "osm-overpass" => Ok(WorkerSource::OsmOverpass),
        "ourairports" => Ok(WorkerSource::OurAirports),
        "openaip" => Ok(WorkerSource::OpenAip),
        "pzk-repeaters" => Ok(WorkerSource::Pzk),
        "brandmeister-talkgroups" => Ok(WorkerSource::BrandmeisterTalkgroups),
        "bts-matcher" => Ok(WorkerSource::BtsMatcher),
        "allstar-nodes" => Ok(WorkerSource::Allstar),
        "m17-reflectors" => Ok(WorkerSource::M17),
        "celestrak" => Ok(WorkerSource::Celestrak),
        "satnogs" => Ok(WorkerSource::Satnogs),
        "uke-siib-broadband" => Ok(WorkerSource::UkeSiibBroadband),
        "uke-telecom-operators" => Ok(WorkerSource::UkeTelecomOperators),
        "uke-unlicensed-equipment" => Ok(WorkerSource::UkeUnlicensedEquipment),
        "uke-numbering" => Ok(WorkerSource::UkeNumbering),
        "lorawan-gateways" => Ok(WorkerSource::LorawanGateways),
        "noaa-swpc" => Ok(WorkerSource::NoaaSwpc),
        "gios-air-quality" => Ok(WorkerSource::GiosAirQuality),
        "sipam-maritime" => Ok(WorkerSource::Sipam),
        "emodnet-bathymetry" => Ok(WorkerSource::EmodnetBathymetry),
        "emodnet-seabed-habitats" => Ok(WorkerSource::EmodnetHabitats),
        "emodnet-human-activities" => Ok(WorkerSource::EmodnetHa),
        "emodnet-ha-cables" => Ok(WorkerSource::EmodnetCables),
        "osm-network-routes" => Ok(WorkerSource::OsmNetworkRoutes),
        "c13-atlas" => Ok(WorkerSource::Atlas),
        "opencellid" => Ok(WorkerSource::OpenCellId),
        "geonames-cities-europe" => Ok(WorkerSource::GeonamesCities),
        "c13-peeringdb" => Ok(WorkerSource::PeeringDb),
        "cloudflare-radar" => Ok(WorkerSource::CloudflareRadar),
        "worldbank-bandwidth" => Ok(WorkerSource::WorldBankBandwidth),
        "network-history-snapshot" => Ok(WorkerSource::NetworkHistorySnapshot),
        other => anyhow::bail!("unsupported WORKER_SOURCE {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noaa_swpc_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" NOAA-SWPC ").expect("noaa-swpc is a known source");
        assert_eq!(source, WorkerSource::NoaaSwpc);
        assert_eq!(source.worker_name(), "noaa-swpc-worker");
        assert_eq!(source.source_key(), "NOAA_SWPC");
    }

    #[test]
    fn uke_dab_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" UKE-DAB ").expect("uke-dab is a known source");
        assert_eq!(source, WorkerSource::UkeDab);
        assert_eq!(source.worker_name(), "uke-dab-worker");
        assert_eq!(source.source_key(), "UKE_DAB");
    }

    #[test]
    fn uke_dvb_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" UKE-DVB ").expect("uke-dvb is a known source");
        assert_eq!(source, WorkerSource::UkeDvb);
        assert_eq!(source.worker_name(), "uke-dvb-worker");
        assert_eq!(source.source_key(), "UKE_DVB");
    }

    #[test]
    fn pzk_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" PZK-REPEATERS ").expect("pzk-repeaters is a known source");
        assert_eq!(source, WorkerSource::Pzk);
        assert_eq!(source.worker_name(), "pzk-repeaters");
        assert_eq!(source.source_key(), "PZK");
    }

    #[test]
    fn brandmeister_talkgroups_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" BRANDMEISTER-TALKGROUPS ")
            .expect("brandmeister-talkgroups is a known source");
        assert_eq!(source, WorkerSource::BrandmeisterTalkgroups);
        assert_eq!(source.worker_name(), "brandmeister-talkgroups");
        assert_eq!(source.source_key(), "BRANDMEISTER_TALKGROUPS");
    }

    #[test]
    fn bts_matcher_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" BTS-MATCHER ").expect("bts-matcher is a known source");
        assert_eq!(source, WorkerSource::BtsMatcher);
        assert_eq!(source.worker_name(), "bts-matcher");
        assert_eq!(source.source_key(), "BTS_MATCH");
        assert_eq!(source.interval().as_secs(), 3_600);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn allstar_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" ALLSTAR-NODES ").expect("allstar-nodes is a known source");
        assert_eq!(source, WorkerSource::Allstar);
        assert_eq!(source.worker_name(), "allstar-nodes");
        assert_eq!(source.source_key(), "ALLSTAR");
    }

    #[test]
    fn m17_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" M17-REFLECTORS ").expect("m17-reflectors is a known source");
        assert_eq!(source, WorkerSource::M17);
        assert_eq!(source.worker_name(), "m17-reflectors");
        assert_eq!(source.source_key(), "M17");
    }

    #[test]
    fn sipam_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" SIPAM-MARITIME ").expect("sipam-maritime is a known source");
        assert_eq!(source, WorkerSource::Sipam);
        assert_eq!(source.worker_name(), "sipam-maritime");
        assert_eq!(source.source_key(), "SIPAM");
    }

    #[test]
    fn emodnet_bathymetry_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" EMODNET-BATHYMETRY ").expect("emodnet-bathymetry is a known source");
        assert_eq!(source, WorkerSource::EmodnetBathymetry);
        assert_eq!(source.worker_name(), "emodnet-bathymetry");
        assert_eq!(source.source_key(), "EMODNET_BATHY");
    }

    #[test]
    fn emodnet_habitats_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" EMODNET-SEABED-HABITATS ")
            .expect("emodnet-seabed-habitats is a known source");
        assert_eq!(source, WorkerSource::EmodnetHabitats);
        assert_eq!(source.worker_name(), "emodnet-seabed-habitats");
        assert_eq!(source.source_key(), "EMODNET_HABITATS");
    }

    #[test]
    fn emodnet_ha_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" EMODNET-HUMAN-ACTIVITIES ")
            .expect("emodnet-human-activities is a known source");
        assert_eq!(source, WorkerSource::EmodnetHa);
        assert_eq!(source.worker_name(), "emodnet-human-activities");
        assert_eq!(source.source_key(), "EMODNET_HA");
        assert_eq!(source.interval().as_secs(), 604_800);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn osm_network_routes_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" OSM-NETWORK-ROUTES ").expect("osm-network-routes is a known source");
        assert_eq!(source, WorkerSource::OsmNetworkRoutes);
        assert_eq!(source.worker_name(), "osm-network-routes");
        assert_eq!(source.source_key(), "OSM");
        assert_eq!(source.interval().as_secs(), 604_800);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn emodnet_ha_cables_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" EMODNET-HA-CABLES ").expect("emodnet-ha-cables is a known source");
        assert_eq!(source, WorkerSource::EmodnetCables);
        assert_eq!(source.worker_name(), "emodnet-ha-cables");
        assert_eq!(source.source_key(), "EMODNET_HA");
        assert_eq!(source.interval().as_secs(), 604_800);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn atlas_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" C13-ATLAS ").expect("c13-atlas is a known source");
        assert_eq!(source, WorkerSource::Atlas);
        assert_eq!(source.worker_name(), "c13-atlas");
        assert_eq!(source.source_key(), "RIPE_ATLAS");
        assert_eq!(source.interval().as_secs(), 86_400);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn opencellid_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" OPENCELLID ").expect("opencellid is a known source");
        assert_eq!(source, WorkerSource::OpenCellId);
        assert_eq!(source.worker_name(), "opencellid");
        assert_eq!(source.source_key(), "OPENCELLID");
        assert_eq!(source.interval().as_secs(), 86_400);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn geonames_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" GEONAMES-CITIES-EUROPE ")
            .expect("geonames-cities-europe is a known source");
        assert_eq!(source, WorkerSource::GeonamesCities);
        assert_eq!(source.worker_name(), "geonames-cities-europe");
        assert_eq!(source.source_key(), "GEONAMES");
        assert_eq!(source.interval().as_secs(), 604_800);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn peeringdb_cli_name_maps_to_the_worker_and_source() {
        let source = parse_source(" C13-PEERINGDB ").expect("c13-peeringdb is a known source");
        assert_eq!(source, WorkerSource::PeeringDb);
        assert_eq!(source.worker_name(), "c13-peeringdb");
        assert_eq!(source.source_key(), "PEERINGDB");
        assert_eq!(source.interval().as_secs(), 86_400);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn cloudflare_radar_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" CLOUDFLARE-RADAR ").expect("cloudflare-radar is a known source");
        assert_eq!(source, WorkerSource::CloudflareRadar);
        assert_eq!(source.worker_name(), "cloudflare-radar");
        assert_eq!(source.source_key(), "CLOUDFLARE_RADAR");
        assert_eq!(source.interval().as_secs(), 86_400);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn worldbank_bandwidth_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" WORLDBANK-BANDWIDTH ").expect("worldbank-bandwidth is a known source");
        assert_eq!(source, WorkerSource::WorldBankBandwidth);
        assert_eq!(source.worker_name(), "worldbank-bandwidth");
        assert_eq!(source.source_key(), "WORLD_BANK_BANDWIDTH");
        assert_eq!(source.interval().as_secs(), 604_800);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn network_history_cli_name_maps_to_the_db_only_worker() {
        let source = parse_source(" NETWORK-HISTORY-SNAPSHOT ")
            .expect("network-history-snapshot is a known source");
        assert_eq!(source, WorkerSource::NetworkHistorySnapshot);
        assert_eq!(source.worker_name(), "network-history-snapshot");
        assert_eq!(source.source_key(), "");
        assert_eq!(source.interval().as_secs(), 86_400);
        assert_eq!(source.retry_interval().as_secs(), 3_600);
    }

    #[test]
    fn gios_cli_name_maps_to_the_worker_and_source() {
        let source =
            parse_source(" GIOS-AIR-QUALITY ").expect("gios-air-quality is a known source");
        assert_eq!(source, WorkerSource::GiosAirQuality);
        assert_eq!(source.worker_name(), "gios-air-quality");
        assert_eq!(source.source_key(), "GIOS");
    }
}
