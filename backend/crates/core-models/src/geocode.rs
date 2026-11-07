//! Deterministic city-centroid geocoding for city-only stations.
//!
//! The reference data is the pinned GeoNames Poland dump imported into
//! `city_centroids`; this module performs no network or database I/O. Each
//! consuming crate loads the unique view and builds a [`CityGeocoder`].
//!
//! Geocoding is deliberately narrow: only a station with no coordinate,
//! `location_precision = UNKNOWN`, and a non-empty `location_name` can receive
//! a centroid. Exact and packed-DMS rows are never rewritten. A city centroid
//! is an area-level approximation and stays labelled `CITY`.

use std::collections::HashMap;

use crate::coords::Coordinate;
use crate::enums::LocationPrecision;
use crate::models::StationDraft;

/// Pinned GeoNames Poland dump URL recorded in station provenance.
pub const GEONAMES_SOURCE_URL: &str = "https://download.geonames.org/export/dump/PL.zip";
/// Dataset name recorded in station provenance.
pub const GEONAMES_DATASET: &str = "geonames-pl-cities";
/// Derived reference file recorded in station provenance.
pub const GEONAMES_FILE: &str = "geonames-pl-cities.tsv";
/// License recorded in station provenance.
pub const GEONAMES_LICENSE: &str = "CC BY 4.0";
/// Attribution required by GeoNames CC BY 4.0.
pub const GEONAMES_ATTRIBUTION: &str = "GeoNames, CC BY 4.0";
/// Version string used by the committed derived dataset.
pub const PINNED_SOURCE_VERSION: &str = "2026-11-07";

/// Pinned metadata for one city-centroid reference load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CityCentroidMeta {
    pub source_version: String,
    pub source_url: String,
    pub attribution: String,
}

impl CityCentroidMeta {
    /// Metadata for the dataset committed in this repository.
    pub fn pinned() -> Self {
        Self {
            source_version: PINNED_SOURCE_VERSION.to_string(),
            source_url: GEONAMES_SOURCE_URL.to_string(),
            attribution: GEONAMES_ATTRIBUTION.to_string(),
        }
    }

    /// Metadata used by unit tests.
    pub fn test() -> Self {
        Self::pinned()
    }
}

/// City centroid lookup keyed by normalized city name.
#[derive(Debug, Clone, PartialEq)]
pub struct CityGeocoder {
    centroids: HashMap<String, Coordinate>,
    meta: CityCentroidMeta,
}

impl CityGeocoder {
    /// Builds a geocoder from `city_centroid_unique` rows.
    ///
    /// A normalized name that appears at two distinct coordinates is ambiguous
    /// and is omitted; the same coordinate repeated is not ambiguous.
    pub fn from_unique_rows<I>(rows: I, meta: CityCentroidMeta) -> Self
    where
        I: IntoIterator<Item = (String, f64, f64)>,
    {
        let mut candidates: HashMap<String, Option<Coordinate>> = HashMap::new();

        for (normalized_name, lat, lon) in rows {
            let Ok(point) = Coordinate::new(lat, lon) else {
                continue;
            };
            candidates
                .entry(normalized_name)
                .and_modify(|current| match current {
                    Some(existing) if *existing == point => {}
                    Some(_) => *current = None,
                    None => {}
                })
                .or_insert(Some(point));
        }

        let centroids = candidates
            .into_iter()
            .filter_map(|(name, point)| point.map(|point| (name, point)))
            .collect();

        Self { centroids, meta }
    }

    /// An empty geocoder for dry runs.
    pub fn empty() -> Self {
        Self::from_unique_rows(std::iter::empty(), CityCentroidMeta::pinned())
    }

    /// Metadata for provenance writes.
    pub fn meta(&self) -> &CityCentroidMeta {
        &self.meta
    }

    /// Number of unique normalized city names.
    pub fn len(&self) -> usize {
        self.centroids.len()
    }

    /// Reports whether the geocoder has no centroid.
    pub fn is_empty(&self) -> bool {
        self.centroids.is_empty()
    }

    /// Applies a centroid to a city-only station.
    ///
    /// Returns `true` only when the station had no location, was `UNKNOWN`,
    /// had a non-empty city name, and matched exactly one centroid.
    pub fn apply(&self, station: &mut StationDraft) -> bool {
        if station.location.is_some() || station.location_precision != LocationPrecision::Unknown {
            return false;
        }

        let Some(location_name) = station.location_name.as_deref() else {
            return false;
        };
        let normalized = normalize_city(location_name);
        if normalized.is_empty() {
            return false;
        }

        let Some(point) = self.centroids.get(&normalized) else {
            return false;
        };

        station.location = Some(*point);
        station.location_precision = LocationPrecision::City;
        true
    }
}

/// Normalizes a Polish city/locality name for a stable lookup.
///
/// Trim, collapse whitespace, lowercase, strip combining marks, map `ł`/`Ł`
/// to `l`, and trim trailing ASCII punctuation. This matches the TypeScript
/// dataset builder; no alias or translation is invented.
pub fn normalize_city(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lowered = collapsed.to_lowercase();

    let mut normalized = String::with_capacity(lowered.len());
    for character in lowered.chars() {
        if ('\u{0300}'..='\u{036f}').contains(&character) {
            continue;
        }
        normalized.push(match character {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' => 'z',
            'ż' => 'z',
            other => other,
        });
    }

    normalized
        .trim_end_matches(|character: char| character.is_ascii_punctuation())
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::{SourceType, StationKind};

    fn station_with(
        location: Option<Coordinate>,
        location_precision: LocationPrecision,
        location_name: Option<&str>,
    ) -> StationDraft {
        let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
        station.location = location;
        station.location_precision = location_precision;
        station.location_name = location_name.map(str::to_string);
        station
    }

    fn warszawa_geocoder() -> CityGeocoder {
        CityGeocoder::from_unique_rows(
            [("warszawa".to_string(), 52.2297, 21.0122)],
            CityCentroidMeta::test(),
        )
    }

    #[test]
    fn normalizes_polish_diacritics_and_case() {
        assert_eq!(normalize_city("  ŁÓDŹ "), "lodz");
        assert_eq!(normalize_city("Wrocław"), "wroclaw");
        assert_eq!(normalize_city("Gdańsk"), "gdansk");
        assert_eq!(normalize_city("Bielsko-Biała"), "bielsko-biala");
        assert_eq!(normalize_city("Warszawa."), "warszawa");
        assert_eq!(normalize_city("  Nowy   Sącz  "), "nowy sacz");
        assert_eq!(normalize_city(""), "");
    }

    #[test]
    fn applies_a_unique_city_centroid_only_to_unknown_locations() {
        let geocoder = warszawa_geocoder();
        let mut city_only = station_with(None, LocationPrecision::Unknown, Some("Warszawa"));
        assert!(geocoder.apply(&mut city_only));
        assert_eq!(city_only.location_precision, LocationPrecision::City);
        assert_eq!(
            city_only.location,
            Some(Coordinate::new(52.2297, 21.0122).unwrap())
        );
        assert_eq!(city_only.location_name.as_deref(), Some("Warszawa"));

        let mut exact = station_with(
            Some(Coordinate::new(52.0, 21.0).unwrap()),
            LocationPrecision::Exact,
            Some("Warszawa"),
        );
        assert!(!geocoder.apply(&mut exact));
        assert_eq!(exact.location_precision, LocationPrecision::Exact);
        assert_eq!(exact.location, Some(Coordinate::new(52.0, 21.0).unwrap()));
    }

    #[test]
    fn leaves_no_match_empty_names_and_non_unknown_stations_alone() {
        let geocoder = warszawa_geocoder();

        let mut no_match = station_with(None, LocationPrecision::Unknown, Some("Kraków"));
        assert!(!geocoder.apply(&mut no_match));
        assert_eq!(no_match.location, None);
        assert_eq!(no_match.location_precision, LocationPrecision::Unknown);

        let mut empty = station_with(None, LocationPrecision::Unknown, Some("   "));
        assert!(!geocoder.apply(&mut empty));
        assert_eq!(empty.location, None);

        let mut missing_name = station_with(None, LocationPrecision::Unknown, None);
        assert!(!geocoder.apply(&mut missing_name));
        assert_eq!(missing_name.location, None);

        // A non-null coordinate must never be replaced even when the precision
        // itself is UNKNOWN (a defensive persisted state).
        let mut unknown_with_point = station_with(
            Some(Coordinate::new(50.0, 20.0).unwrap()),
            LocationPrecision::Unknown,
            Some("Warszawa"),
        );
        assert!(!geocoder.apply(&mut unknown_with_point));
        assert_eq!(
            unknown_with_point.location,
            Some(Coordinate::new(50.0, 20.0).unwrap())
        );

        let mut packed = station_with(None, LocationPrecision::PackedDms, Some("Warszawa"));
        assert!(!geocoder.apply(&mut packed));
        assert_eq!(packed.location_precision, LocationPrecision::PackedDms);
    }

    #[test]
    fn omits_ambiguous_names_but_keeps_repeated_identical_coordinates() {
        let geocoder = CityGeocoder::from_unique_rows(
            [
                ("lodz".to_string(), 51.77, 19.47),
                ("lodz".to_string(), 52.25, 16.74),
                ("poznan".to_string(), 52.4069, 16.9299),
                ("poznan".to_string(), 52.4069, 16.9299),
            ],
            CityCentroidMeta::test(),
        );

        let mut ambiguous = station_with(None, LocationPrecision::Unknown, Some("Łódź"));
        assert!(!geocoder.apply(&mut ambiguous));
        assert_eq!(ambiguous.location, None);
        assert_eq!(ambiguous.location_precision, LocationPrecision::Unknown);

        let mut repeated = station_with(None, LocationPrecision::Unknown, Some("Poznań"));
        assert!(geocoder.apply(&mut repeated));
        assert_eq!(
            repeated.location,
            Some(Coordinate::new(52.4069, 16.9299).unwrap())
        );
        assert_eq!(geocoder.len(), 1);
    }

    #[test]
    fn ignores_invalid_coordinates_but_keeps_the_metadata() {
        let meta = CityCentroidMeta::test();
        let geocoder =
            CityGeocoder::from_unique_rows([("broken".to_string(), 200.0, 21.0)], meta.clone());

        assert!(geocoder.is_empty());
        assert_eq!(geocoder.meta(), &meta);
        assert_eq!(meta.source_url, GEONAMES_SOURCE_URL);
        assert_eq!(meta.attribution, GEONAMES_ATTRIBUTION);
    }

    #[test]
    fn committed_dataset_covers_major_polish_cities() {
        let tsv = include_str!("../../../../data/geonames-pl-cities.tsv");
        let mut rows = Vec::new();

        for line in tsv.lines().skip(1) {
            let columns: Vec<&str> = line.split('\t').collect();
            assert_eq!(columns.len(), 4, "unexpected TSV row: {line}");
            let lat = columns[2].parse::<f64>().expect("valid latitude");
            let lon = columns[3].parse::<f64>().expect("valid longitude");
            rows.push((columns[1].to_string(), lat, lon));
        }

        assert!(
            rows.len() > 40_000,
            "committed dataset is unexpectedly small: {} rows",
            rows.len()
        );

        let geocoder = CityGeocoder::from_unique_rows(rows, CityCentroidMeta::test());
        for city in ["warszawa", "krakow", "lodz", "poznan", "wroclaw", "gdansk"] {
            assert!(
                geocoder.centroids.contains_key(city),
                "committed dataset is missing {city}"
            );
        }

        // The builder's rank policy must leave exactly one coordinate for
        // Kraków even though synthetic tests alone cannot catch this.
        assert_eq!(
            geocoder.centroids.get("krakow"),
            Some(&Coordinate::new(50.06143, 19.93658).unwrap())
        );
    }
}
