//! What a column can hold.

/// The type of a column, as far as an invented value has to fit it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    /// The largest and the lowest number, without its sign.
    Integer {
        most: u64,
        least: u64,
        is_flag: bool,
    },
    Decimal,
    Float {
        largest: f64,
    },
    Bit(u32),
    Date,
    DateTime,
    Timestamp,
    Time,
    Year,
    /// Characters, and at most how many of them.
    Text(u64),
    Binary(u64),
    Enum(Vec<Vec<u8>>),
    Set(Vec<Vec<u8>>),
    Json,
    Geometry(Geometry),
    Vector,
    Uuid,
    Inet4,
    Inet6,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Geometry {
    Point,
    Line,
    Polygon,
    MultiPoint,
    MultiLine,
    MultiPolygon,
    Collection,
}

impl Shape {
    /// What to look at first: texts, then numbers, then dates.
    pub(crate) fn rank(&self) -> u8 {
        match self {
            Self::Integer { .. }
            | Self::Decimal
            | Self::Float { .. }
            | Self::Bit(_)
            | Self::Year => 1,
            Self::Date | Self::DateTime | Self::Timestamp | Self::Time => 2,
            _ => 0,
        }
    }

    /// Reads the name of a type with what stands in its brackets.
    pub(crate) fn new(name: &str, arguments: &[Vec<u8>], is_unsigned: bool) -> Self {
        let first = arguments
            .first()
            .and_then(|argument| std::str::from_utf8(argument).ok()?.parse::<u64>().ok());
        let integer = |bits: u32| {
            let most = if is_unsigned {
                u64::MAX >> (64 - bits)
            } else {
                (1 << (bits - 1)) - 1
            };
            Self::Integer {
                most,
                least: if is_unsigned { 0 } else { 1 << (bits - 1) },
                is_flag: name == "boolean" || (name == "tinyint" && first == Some(1)),
            }
        };
        match name {
            "tinyint" | "boolean" => integer(8),
            "smallint" => integer(16),
            "mediumint" => integer(24),
            "int" | "integer" => integer(32),
            "bigint" => integer(64),
            "decimal" | "numeric" => Self::Decimal,
            "float" => Self::Float {
                largest: f64::from(f32::MAX),
            },
            "double" | "real" => Self::Float { largest: f64::MAX },
            "bit" => Self::Bit(first.and_then(|bits| u32::try_from(bits).ok()).unwrap_or(1)),
            "date" => Self::Date,
            "datetime" => Self::DateTime,
            "timestamp" => Self::Timestamp,
            "time" => Self::Time,
            "year" => Self::Year,
            "char" | "varchar" => Self::Text(first.unwrap_or(1)),
            "tinytext" => Self::Text(255),
            "text" => Self::Text(65_535),
            "mediumtext" => Self::Text(16_777_215),
            "longtext" => Self::Text(4_294_967_295),
            "binary" | "varbinary" => Self::Binary(first.unwrap_or(1)),
            "tinyblob" => Self::Binary(255),
            "blob" => Self::Binary(65_535),
            "mediumblob" => Self::Binary(16_777_215),
            "longblob" => Self::Binary(4_294_967_295),
            "enum" => Self::Enum(arguments.to_vec()),
            "set" => Self::Set(arguments.to_vec()),
            "json" => Self::Json,
            "point" => Self::Geometry(Geometry::Point),
            "geometry" | "geomcollection" | "geometrycollection" => {
                Self::Geometry(Geometry::Collection)
            }
            "linestring" => Self::Geometry(Geometry::Line),
            "polygon" => Self::Geometry(Geometry::Polygon),
            "multipoint" => Self::Geometry(Geometry::MultiPoint),
            "multilinestring" => Self::Geometry(Geometry::MultiLine),
            "multipolygon" => Self::Geometry(Geometry::MultiPolygon),
            "vector" => Self::Vector,
            "uuid" => Self::Uuid,
            "inet4" => Self::Inet4,
            "inet6" => Self::Inet6,
            _ => Self::Unknown,
        }
    }
}

impl Geometry {
    /// The smallest valid one, as the server stores it: the reference system,
    /// then well known binary.
    pub(crate) fn smallest(self, reference_system: [u8; 4]) -> Vec<u8> {
        let mut out = reference_system.to_vec();
        match self {
            Self::Point => point(&mut out),
            Self::Line => line(&mut out),
            Self::Polygon => polygon(&mut out),
            Self::MultiPoint => {
                header(4, 1, &mut out);
                point(&mut out);
            }
            Self::MultiLine => {
                header(5, 1, &mut out);
                line(&mut out);
            }
            Self::MultiPolygon => {
                header(6, 1, &mut out);
                polygon(&mut out);
            }
            Self::Collection => {
                header(7, 1, &mut out);
                point(&mut out);
            }
        }
        out
    }
}

fn header(kind: u32, parts: u32, out: &mut Vec<u8>) {
    out.push(1);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&parts.to_le_bytes());
}

fn positions(positions: &[(f64, f64)], out: &mut Vec<u8>) {
    for (x, y) in positions {
        out.extend_from_slice(&x.to_le_bytes());
        out.extend_from_slice(&y.to_le_bytes());
    }
}

fn point(out: &mut Vec<u8>) {
    out.push(1);
    out.extend_from_slice(&1_u32.to_le_bytes());
    positions(&[(0.0, 0.0)], out);
}

fn line(out: &mut Vec<u8>) {
    header(2, 2, out);
    positions(&[(0.0, 0.0), (1.0, 1.0)], out);
}

fn polygon(out: &mut Vec<u8>) {
    header(3, 1, out);
    out.extend_from_slice(&4_u32.to_le_bytes());
    positions(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0)], out);
}
