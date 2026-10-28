//! Link-budget and line-of-sight helpers for VHF/UHF propagation.
//!
//! The models are deliberately simple: free-space path loss plus receiver
//! characteristics for the link budget, and a smooth-earth Fresnel check for
//! geometric visibility. They are suitable for coverage estimates, not for
//! interference studies.

/// Speed of light in metres per second.
const SPEED_OF_LIGHT_M_S: f64 = 299_792_458.0;

/// Mean Earth radius in metres, matching the sphere used for curvature drop.
const EARTH_RADIUS_M: f64 = 6_371_000.0;

/// Extra path loss below the receiver sensitivity that still counts as
/// marginal reception.
const MARGINAL_MARGIN_DB: f64 = 6.0;

/// Receiver characteristics used by [`received_power_dbm`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Receiver {
    /// Minimum usable signal level in dBm.
    pub sensitivity_dbm: f64,
    /// Receive antenna gain in dBi.
    pub antenna_gain_dbi: f64,
    /// Feedline loss between antenna and receiver in dB.
    pub feedline_loss_db: f64,
}

impl Default for Receiver {
    fn default() -> Self {
        Self {
            sensitivity_dbm: -100.0,
            antenna_gain_dbi: 0.0,
            feedline_loss_db: 0.0,
        }
    }
}

/// How well a signal compares against a receiver's sensitivity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audibility {
    /// Received power is at or above the sensitivity.
    Audible,
    /// Received power is below sensitivity but within the marginal margin.
    Marginal,
    /// Received power is more than the marginal margin below sensitivity.
    OutOfRange,
}

/// Free-space path loss in dB for a distance in kilometres and a frequency in
/// hertz.
///
/// Uses the practical form
/// `20*log10(distance_km) + 20*log10(freq_hz / 1_000_000) + 32.44`.
pub fn fspl_db(distance_km: f64, freq_hz: i64) -> f64 {
    let freq_mhz = freq_hz as f64 / 1_000_000.0;
    20.0 * distance_km.log10() + 20.0 * freq_mhz.log10() + 32.44
}

/// Received power in dBm for an EIRP in dBm, a distance in kilometres, a
/// frequency in hertz, and a receiver.
///
/// Applies free-space path loss and then the receiver antenna gain and
/// feedline loss.
pub fn received_power_dbm(
    eirp_dbm: f64,
    distance_km: f64,
    freq_hz: i64,
    receiver: &Receiver,
) -> f64 {
    eirp_dbm - fspl_db(distance_km, freq_hz) + receiver.antenna_gain_dbi - receiver.feedline_loss_db
}

/// Classifies received power against a sensitivity.
///
/// Reception is audible at or above sensitivity, marginal down to 6 dB below
/// sensitivity, and out of range beyond that.
pub fn classify_audibility(received_power_dbm: f64, sensitivity_dbm: f64) -> Audibility {
    if received_power_dbm >= sensitivity_dbm {
        Audibility::Audible
    } else if received_power_dbm >= sensitivity_dbm - MARGINAL_MARGIN_DB {
        Audibility::Marginal
    } else {
        Audibility::OutOfRange
    }
}

/// Converts ERP in dBW to EIRP in dBm.
///
/// A half-wave dipole has 2.15 dB gain over an isotropic radiator, and dBW to
/// dBm adds 30 dB.
pub fn erp_dbw_to_eirp_dbm(erp_dbw: f64) -> f64 {
    erp_dbw + 32.15
}

/// Earth curvature drop in metres at the midpoint of a path.
///
/// Uses `(distance_m)^2 / (8 * EARTH_RADIUS_M)`, equivalent to `d1*d2/(2R)`
/// for equal halves.
pub fn earth_curvature_drop_m(distance_km: f64) -> f64 {
    let distance_m = distance_km * 1000.0;
    distance_m * distance_m / (8.0 * EARTH_RADIUS_M)
}

/// First Fresnel zone radius in metres at a point between two antennas.
///
/// `d1_km` and `d2_km` are the distances from each antenna to the point, and
/// `freq_hz` is the frequency in hertz.
pub fn fresnel_radius_m(d1_km: f64, d2_km: f64, freq_hz: i64) -> f64 {
    let d1_m = d1_km * 1000.0;
    let d2_m = d2_km * 1000.0;
    let wavelength_m = SPEED_OF_LIGHT_M_S / freq_hz as f64;
    (wavelength_m * d1_m * d2_m / (d1_m + d2_m)).sqrt()
}

/// Geometric line-of-sight result for a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LosGeometry {
    /// Earth curvature drop at the midpoint in metres.
    pub curvature_drop_m: f64,
    /// First Fresnel zone radius at the midpoint in metres.
    pub fresnel_radius_m: f64,
    /// Whether the path clears the Fresnel zone at the midpoint.
    pub clear: bool,
}

/// Checks geometric line of sight between two antennas.
///
/// The path is clear when the combined antenna heights, reduced by the earth
/// curvature drop at the midpoint, still reach the first Fresnel zone radius.
pub fn geometric_los(
    distance_km: f64,
    freq_hz: i64,
    antenna_a_m: f64,
    antenna_b_m: f64,
) -> LosGeometry {
    let curvature_drop_m = earth_curvature_drop_m(distance_km);
    let midpoint_km = distance_km / 2.0;
    let fresnel_radius_m = fresnel_radius_m(midpoint_km, midpoint_km, freq_hz);
    let clear = antenna_a_m + antenna_b_m - curvature_drop_m >= fresnel_radius_m;

    LosGeometry {
        curvature_drop_m,
        fresnel_radius_m,
        clear,
    }
}
