//! String-valued domain enums whose wire values match the database contract.

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident => $value:literal),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
        )]
        pub enum $name {
            $(
                #[serde(rename = $value)]
                $variant,
            )*
        }

        impl $name {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The database wire value for this variant.
            pub const fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)*
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::error::ParseError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let upper = s.trim().to_uppercase();
                match upper.as_str() {
                    $($value => Ok(Self::$variant),)*
                    other => Err(crate::error::ParseError::UnknownEnumValue {
                        enum_name: stringify!($name),
                        value: other.to_string(),
                    }),
                }
            }
        }
    };
}

string_enum! {
    /// Where a station record originated.
    pub enum SourceType {
        Rrl => "RRL",
        Radiolink => "RADIOLINK",
        BroadcastRadio => "BROADCAST_RADIO",
        BroadcastTv => "BROADCAST_TV",
        Amateur => "AMATEUR",
        Airport => "AIRPORT",
        Pwp => "PWP",
        Gsm => "GSM",
        Pkp => "PKP",
        Registry => "REGISTRY",
        Community => "COMMUNITY",
        Manual => "MANUAL",
    }
}

string_enum! {
    /// Station kind code from the UKE registry.
    pub enum StationKind {
        Fb => "FB",
        Fs => "FS",
        Ml => "ML",
        Mo => "MO",
        Fc => "FC",
        Ms => "MS",
        Fw => "FW",
        Link => "LINK",
        Site => "SITE",
        Airport => "AIRPORT",
        Repeater => "REPEATER",
        Broadcast => "BROADCAST",
    }
}

string_enum! {
    /// Modulation scheme.
    pub enum Modulation {
        Am => "AM",
        Fm => "FM",
        Ssb => "SSB",
        Cw => "CW",
        Pm => "PM",
        Pulse => "PULSE",
        Ofdm => "OFDM",
        Digital => "DIGITAL",
        Unknown => "UNKNOWN",
    }
}

string_enum! {
    /// How precisely a station's location is known.
    pub enum LocationPrecision {
        Exact => "EXACT",
        PackedDms => "PACKED_DMS",
        City => "CITY",
        Unknown => "UNKNOWN",
    }
}

string_enum! {
    /// Confidence in a station record.
    pub enum DataQuality {
        High => "HIGH",
        Medium => "MEDIUM",
        Low => "LOW",
        Unknown => "UNKNOWN",
    }
}

string_enum! {
    /// Role a frequency channel plays for a station.
    pub enum ChannelRole {
        Tx => "TX",
        Rx => "RX",
        Link => "LINK",
        Broadcast => "BROADCAST",
    }
}

string_enum! {
    /// Where a modulation value came from.
    pub enum ModulationSource {
        Source => "SOURCE",
        Itu => "ITU",
        Inferred => "INFERRED",
        None => "NONE",
    }
}

string_enum! {
    /// Antenna polarization.
    pub enum Polarization {
        Horizontal => "H",
        Vertical => "V",
        Mixed => "M",
        RightCircular => "R",
        LeftCircular => "L",
    }
}

string_enum! {
    /// Lifecycle status of a station.
    pub enum StationStatus {
        Active => "ACTIVE",
        Expired => "EXPIRED",
        ConfirmedDead => "CONFIRMED_DEAD",
    }
}

string_enum! {
    /// Mobile network generation.
    pub enum NetworkType {
        Gsm => "GSM",
        GsmR => "GSM-R",
        Umts => "UMTS",
        Lte => "LTE",
        Nr => "NR",
        Cdma => "CDMA",
        Iot => "IOT",
        Unknown => "UNKNOWN",
    }
}

string_enum! {
    /// Classification of a network site.
    pub enum SiteCategory {
        Bts => "BTS",
        Other => "OTHER",
    }
}

// The `string_enum!` macro does not support variant attributes, so `Bts`
// cannot be marked with `#[default]` and derived here.
#[allow(clippy::derivable_impls)]
impl Default for SiteCategory {
    fn default() -> Self {
        Self::Bts
    }
}

string_enum! {
    /// Registry dataset a non-station reference entry came from.
    pub enum RegistryType {
        MaritimeShip => "MARITIME_SHIP",
        MaritimeCoast => "MARITIME_COAST",
        AviationAircraft => "AVIATION_AIRCRAFT",
        Radiolocation => "RADIOLOCATION",
        Radionavigation => "RADIONAVIGATION",
    }
}

/// The ingest sources the platform expects a run for.
///
/// This is the single source of truth shared by the API's data-status view and
/// the ingestor's `Source` list; the `uke-ingestor` tests assert they match.
/// `SourceType::ALL` is not used because it also contains community and manual
/// sources, which have no scheduled ingest run.
pub const INGEST_SOURCE_NAMES: [&str; 10] = [
    "RRL",
    "RADIOLINK",
    "PWP",
    "BROADCAST_RADIO",
    "BROADCAST_TV",
    "AMATEUR",
    "AIRPORT",
    "GSM",
    "PKP",
    "REGISTRY",
];
