# Step 2 Handoff — core-models

## Current state

- Repo: `/home/ubuntu/rf-platform`
- Branch: `Master`
- HEAD: `5a33d5a` (`fix: restrict local ports, pin images, and verify S3 in smoke`)
- Working tree: clean
- Foundation plan: `docs/superpowers/plans/2026-10-25-rf-platform-foundation.md`
- Acceptance: `make smoke` passes on merged `Master`, including a cold-start with fresh volumes
- Local compose: `rf-platform-postgis-1`, `rf-platform-redis-1`, `rf-platform-seaweedfs-1` are running; published ports are loopback-only (`127.0.0.1:5432`, `127.0.0.1:6379`, `127.0.0.1:8333`). Stop with `make down`.
- Local `.env` exists (ignored), copied from `.env.example`.
- Model routing for SDD: implementers `opencode-go/deepseek-v4.1-flash#high`; reviewers `opencode-go/deepseek-v4.1-flash#max`.

## Next action

1. Write `docs/superpowers/plans/2026-10-25-core-models.md` using the `writing-plans` skill.
2. Execute it with `subagent-driven-development`.
3. Scope is a pure Rust library: parsers, normalized models, keys/hashes, and tests. No DB, no network, no ingestion.

## Research facts to preserve

### Coordinate formats in real 2026 sources

- RRL: `21E03'40"` (lon), `51N02'21"` (lat) — DMS with hemisphere.
- Radiolinks: `18E43'49.2''`, `54N20'45.3''` — decimal seconds, double apostrophe.
- GSM: `21E04'59"`, `52N04'44"`.
- Broadcast (radio/TV): `19E19'41"`, `49N51'00"`.
- Airport BIP PDF: packed DMS, e.g. `212744` (lon), `501920` (lat).
- PWP XLSX: packed DMS, e.g. `192405` (lon), `500828` (lat).
- PUWG-92 is not used by current 2026 snapshots; keep a legacy parser. NMT example: `x=486617&y=637928` → height `110.7`.
- Amateur records have no coordinates, only city/locality; geocode city-level later, `location_precision = CITY`.
- 749 RRL rows have no coordinates; store with `location NULL` and `location_precision = UNKNOWN`.
- 39,180 RRL rows have no location name; `location_name` is nullable.

### Frequencies

- RRL: comma-separated MHz, up to 58 per row; split into per-channel records.
- Radiolinks: GHz; `Nr_kan` sometimes has a trailing apostrophe.
- PWP: GHz; radio/TV: MHz; airport: MHz.
- Store exact Hz as `i64`; never float.

### ITU emission codes observed in the airport PDF

`5K00A3EJN`, `6K80A3EJN`, `V1DBN`, `V7DXX`, `A8XXF`, `A9WWF`, `14K0G1D`,
`A3E`, `A2D`, `13K0A2D`, `P0N`, `12M0M1D`, `J3E`, `5K40J3E`,
`20M0A1DAN`, `A9W`, `20K0A9W`, `6K00A3E`, `32K3A7N`, `A8N`, `M7WAN`.

The decoder must be tolerant: parse bandwidth when present, extract the
modulation/nature code, and return `UNKNOWN` for non-standard/truncated
codes rather than guessing.

### RRL facts

- 65,289 source rows → 247,909 channel rows after splitting.
- 35,106 rows contain multiple frequencies; max 58.
- `station_kind`: `FB`, `ML`, `MO`, `FS`, `FC`, `MS`, `FW`.
- PKP: 18,099 rows, of which 18,003 are PKP PLK.
- `ERP` is dBW; `R obsł` is coverage radius in km; also azimuth,
  elevation, polarization, antenna gain, antenna height, ground height.
- Exact duplicate rows: 2,363; preserve `occurrence_count`/dedup semantics.

### Radiolinks facts

- 102,186 rows; 38,622 permits; 33,810 canonical endpoint pairs;
  76,965 unique pair+frequency; reverse duplicates are common.
- Need `link_group_key`; one station per link group, one channel per
  frequency. Do not collapse by endpoint pair alone.

### Broadcast facts

- Radio: dataset 723 CSV; TV: dataset 994 CSV.
- WGS84 DMS; ERP dBW and kW; 36-direction antenna pattern every 10°.
- TV includes DVB-T2 and 5G Broadcast experiments.

### Amateur facts

- 17,571 individuals, 697 clubs, 467 individual devices, 351 club devices.
- Category 5 devices are repeaters/APRS/beacons.
- No coordinates; CP1250; city/locality only.
- Do not ingest personal names/addresses from club records (RODO).

### GSM facts

- Dataset 1075 has 20 XLSX files (GSM/UMTS/LTE/5G/CDMA).
- No frequency; only location, TERYT, `IdStacji`, DMS coordinates.
- Model in `network_sites`, not `stations`.

### PWP facts

- Dataset 940 XLSX; packed DMS; TERYT; coverage radius; GHz; dBm.

### Airport facts

- BIP PDF: 32 pages, 883 rows, 642 unique coordinate pairs.
- Use `pdftotext -layout` in the ingestor; core-models only parses strings.

### Keys and hashes

- `business_key`: stable station identity, lowercase SHA-256 hex, 64 chars.
  Proposed identity fields: `source_type | permit_number | station_name |
  station_kind | lat | lon | coverage_radius_km`.
- `channel_key`: `freq_tx_hz | freq_rx_hz | bandwidth_hz | azimuth_deg |
  antenna_height_agl | polarization | channel_role`.
- `row_hash`: normalized technical fields, including sorted channels.
- `link_group_key`: permit + canonical endpoint pair.

### Models/enums to define

`SourceType`, `StationKind`, `Modulation`, `LocationPrecision`,
`DataQuality`, `ChannelRole`, `StationDraft`, `ChannelDraft`,
`SourceDraft` (exact names to be decided in the Step 2 plan).

### Tests and fixtures

Use the real strings above as parser fixtures. Keep fixtures small and
anonymized; no personal data. Include:

- DMS with hemisphere, decimal seconds, double apostrophe.
- Packed DMS.
- PUWG-92 round-trip and a known point.
- Frequency lists, comma decimals, trailing apostrophes.
- Excel dates, `DD.MM.YYYY`, ISO dates.
- ITU codes above, including non-standard fallbacks.
- Duplicate/exact-row dedup semantics and occurrence counts.
- Key/hash stability across equivalent normalized inputs.

### Constraints and decisions

- Data cutoff: 2026-01-01.
- No APRS, Signal Wiki, Uniden, device registry (dataset 53).
- No paid AIP; airband public sources only.
- No OpenRailwayMap public tiles.
- `stations` + `station_channels` + `station_sources` model.
- `location` nullable only with `location_precision = UNKNOWN`.
- Use latest stable Rust 1.99.1; `proj4rs` for EPSG:2180; no libproj.
- Suggested crates: `thiserror`, `serde`, `serde_json`, `sha2`, `hex`,
  `proj4rs`, `regex`, `chrono` or `time`.
- Step 2 must remain pure: no DB, no network, no file-system ingestion.

## SDD notes

- Foundation SDD workspace was deleted after merge; git history is the record.
- For Step 2, create a new SDD workspace from the new plan and a new
  isolated worktree/branch.
- Do not reuse the deleted foundation ledger.
