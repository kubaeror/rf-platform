//! Minimal Mapbox Vector Tile protobuf reader shared by the tile tests.
//!
//! The decoder only understands the subset the API emits: a tile is a sequence
//! of layers, each with a name, keys, values, and feature tag lists. It is
//! intentionally test-only and is not a general MVT implementation.

/// One decoded MVT layer.
pub struct MvtLayer {
    pub name: String,
    pub keys: Vec<String>,
    pub values: Vec<MvtValue>,
    pub features: Vec<Vec<u32>>,
    /// Decoded point coordinates per feature, aligned with `features`.
    pub geometries: Vec<Vec<(i64, i64)>>,
}

/// One decoded MVT property value.
#[derive(Debug, Clone, PartialEq)]
pub enum MvtValue {
    String(String),
    Float(f32),
    Double(f64),
    Int(i64),
    UInt(u64),
    SInt(i64),
    Bool(bool),
}

impl MvtValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) | Self::SInt(value) => Some(*value),
            Self::UInt(value) => i64::try_from(*value).ok(),
            Self::Double(value) if value.fract() == 0.0 => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

impl MvtLayer {
    /// Decodes a feature's packed tag list into key/value pairs.
    pub fn properties<'a>(&'a self, tags: &[u32]) -> Vec<(&'a str, &'a MvtValue)> {
        tags.as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| {
                let key = self.keys.get(pair[0] as usize)?;
                let value = self.values.get(pair[1] as usize)?;
                Some((key.as_str(), value))
            })
            .collect()
    }
}

/// Decodes every layer in a tile.
pub fn mvt_layers(bytes: &[u8]) -> Vec<MvtLayer> {
    let mut layers = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("tile field header");
        let field = header >> 3;
        let wire = header & 7;
        if field == 3 && wire == 2 {
            let layer = read_length_delimited(bytes, &mut position).expect("layer");
            layers.push(parse_mvt_layer(layer));
        } else {
            skip_field(bytes, &mut position, wire);
        }
    }

    layers
}

fn parse_mvt_layer(bytes: &[u8]) -> MvtLayer {
    let mut name = String::new();
    let mut keys = Vec::new();
    let mut values = Vec::new();
    let mut features = Vec::new();
    let mut geometries = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("layer field header");
        let field = header >> 3;
        let wire = header & 7;
        match (field, wire) {
            (1, 2) => {
                name = String::from_utf8_lossy(
                    read_length_delimited(bytes, &mut position).expect("layer name"),
                )
                .into_owned();
            }
            (2, 2) => {
                let feature = read_length_delimited(bytes, &mut position).expect("feature");
                let (tags, geometry) = parse_mvt_feature(feature);
                features.push(tags);
                geometries.push(geometry);
            }
            (3, 2) => {
                keys.push(
                    String::from_utf8_lossy(
                        read_length_delimited(bytes, &mut position).expect("layer key"),
                    )
                    .into_owned(),
                );
            }
            (4, 2) => {
                let value = read_length_delimited(bytes, &mut position).expect("layer value");
                values.push(parse_mvt_value(value));
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    MvtLayer {
        name,
        keys,
        values,
        features,
        geometries,
    }
}

fn parse_mvt_value(bytes: &[u8]) -> MvtValue {
    let mut value = MvtValue::String(String::new());
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("value field header");
        let field = header >> 3;
        let wire = header & 7;
        match (field, wire) {
            (1, 2) => {
                value = MvtValue::String(
                    String::from_utf8_lossy(
                        read_length_delimited(bytes, &mut position).expect("string value"),
                    )
                    .into_owned(),
                );
            }
            (2, 5) => {
                value = MvtValue::Float(f32::from_le_bytes(
                    read_fixed32(bytes, &mut position).expect("float value"),
                ));
            }
            (3, 1) => {
                value = MvtValue::Double(f64::from_le_bytes(
                    read_fixed64(bytes, &mut position).expect("double value"),
                ));
            }
            (4, 0) => {
                value = MvtValue::Int(read_varint(bytes, &mut position).expect("int value") as i64);
            }
            (5, 0) => {
                value = MvtValue::UInt(read_varint(bytes, &mut position).expect("uint value"));
            }
            (6, 0) => {
                let raw = read_varint(bytes, &mut position).expect("sint value");
                value = MvtValue::SInt(((raw >> 1) as i64) ^ -((raw & 1) as i64));
            }
            (7, 0) => {
                value = MvtValue::Bool(read_varint(bytes, &mut position).expect("bool value") != 0);
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    value
}

fn parse_mvt_feature(bytes: &[u8]) -> (Vec<u32>, Vec<(i64, i64)>) {
    let mut tags = Vec::new();
    let mut geometry = Vec::new();
    let mut position = 0;

    while position < bytes.len() {
        let header = read_varint(bytes, &mut position).expect("feature field header");
        let field = header >> 3;
        let wire = header & 7;
        match (field, wire) {
            (2, 2) => {
                let packed = read_length_delimited(bytes, &mut position).expect("feature tags");
                let mut packed_position = 0;
                while packed_position < packed.len() {
                    tags.push(
                        read_varint(packed, &mut packed_position).expect("packed tag") as u32,
                    );
                }
            }
            (4, 2) => {
                let packed = read_length_delimited(bytes, &mut position).expect("feature geometry");
                geometry = parse_mvt_geometry(packed);
            }
            _ => skip_field(bytes, &mut position, wire),
        }
    }

    (tags, geometry)
}

fn parse_mvt_geometry(bytes: &[u8]) -> Vec<(i64, i64)> {
    let mut points = Vec::new();
    let mut position = 0;
    let mut cursor_x = 0_i64;
    let mut cursor_y = 0_i64;

    while position < bytes.len() {
        let command_integer = read_varint(bytes, &mut position).expect("geometry command") as u32;
        let command = command_integer & 0x7;
        let count = command_integer >> 3;
        // MoveTo(1)/LineTo(2) carry count parameter pairs; ClosePath(7) is a
        // command with no parameters (its count is 1). Other commands are not
        // emitted by the API but skipping their params keeps the cursor safe.
        if command == 7 {
            continue;
        }
        for _ in 0..count {
            let dx_raw = read_varint(bytes, &mut position).expect("geometry dx") as i64;
            let dy_raw = read_varint(bytes, &mut position).expect("geometry dy") as i64;
            let dx = (dx_raw >> 1) ^ -(dx_raw & 1);
            let dy = (dy_raw >> 1) ^ -(dy_raw & 1);
            cursor_x += dx;
            cursor_y += dy;
            if command == 1 || command == 2 {
                points.push((cursor_x, cursor_y));
            }
        }
    }

    points
}

fn read_varint(bytes: &[u8], position: &mut usize) -> Option<u64> {
    let mut value = 0_u64;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(*position)?;
        *position += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

fn read_length_delimited<'a>(bytes: &'a [u8], position: &mut usize) -> Option<&'a [u8]> {
    let length = read_varint(bytes, position)? as usize;
    let end = position.checked_add(length)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    Some(slice)
}

fn read_fixed32(bytes: &[u8], position: &mut usize) -> Option<[u8; 4]> {
    let end = position.checked_add(4)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    slice.try_into().ok()
}

fn read_fixed64(bytes: &[u8], position: &mut usize) -> Option<[u8; 8]> {
    let end = position.checked_add(8)?;
    let slice = bytes.get(*position..end)?;
    *position = end;
    slice.try_into().ok()
}

fn skip_field(bytes: &[u8], position: &mut usize, wire: u64) {
    match wire {
        0 => {
            read_varint(bytes, position);
        }
        1 => *position = position.saturating_add(8),
        2 => {
            if let Some(length) = read_varint(bytes, position) {
                *position = position.saturating_add(length as usize);
            }
        }
        5 => *position = position.saturating_add(4),
        _ => *position = bytes.len(),
    }
}
