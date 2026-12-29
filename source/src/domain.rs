use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DB_NUMBER: u16 = 1;
pub const DB_READ_START: u32 = 0;
pub const DB_READ_LENGTH: u32 = 36;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlcData {
    pub feed_pump_state: bool,
    pub add_pump_state: bool,
    pub air_pump_state: bool,
    pub circle_pump_state: bool,
    pub out_valve_state: bool,
    pub system_state: bool,
    pub pressure_in: f32,
    pub pressure_out: f32,
    pub temp_in: f32,
    pub temp_out: f32,
    pub pressure_boiler: f32,
    pub level_boiler: f32,
    pub temp_boiler: f32,
    pub level_tank: f32,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum PlcDecodeError {
    #[error("PLC Data Read Error: expected 36 bytes, received {actual}")]
    InvalidLength { actual: usize },
}

impl PlcData {
    /// Matches `PlcDataService.GetPLCData` byte-for-byte for a complete DB1 read.
    pub fn decode_db1(bytes: &[u8]) -> Result<Self, PlcDecodeError> {
        if bytes.len() != DB_READ_LENGTH as usize {
            return Err(PlcDecodeError::InvalidLength {
                actual: bytes.len(),
            });
        }

        Ok(Self {
            feed_pump_state: bit(bytes[0], 0),
            add_pump_state: bit(bytes[0], 1),
            air_pump_state: bit(bytes[0], 2),
            circle_pump_state: bit(bytes[0], 3),
            out_valve_state: bit(bytes[0], 4),
            system_state: bit(bytes[2], 0),
            pressure_in: real(bytes, 4),
            pressure_out: real(bytes, 8),
            temp_in: real(bytes, 12),
            temp_out: real(bytes, 16),
            pressure_boiler: real(bytes, 20),
            level_boiler: real(bytes, 24),
            temp_boiler: real(bytes, 28),
            level_tank: real(bytes, 32),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlPoint {
    FeedPump,
    AddPump,
    AirPump,
    CirclePump,
    OutletValve,
}

impl ControlPoint {
    pub const ALL: [Self; 5] = [
        Self::FeedPump,
        Self::AddPump,
        Self::AirPump,
        Self::CirclePump,
        Self::OutletValve,
    ];

    pub const fn db_byte(self) -> u32 {
        match self {
            Self::FeedPump | Self::AddPump | Self::AirPump | Self::CirclePump => 100,
            Self::OutletValve => 101,
        }
    }

    pub const fn start_bit(self) -> u8 {
        match self {
            Self::FeedPump => 0,
            Self::AddPump => 2,
            Self::AirPump => 4,
            Self::CirclePump => 6,
            Self::OutletValve => 0,
        }
    }

    pub const fn stop_bit(self) -> u8 {
        self.start_bit() + 1
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FeedPump => "Inlet Pump",
            Self::AddPump => "Water Filling Pump",
            Self::AirPump => "Gas Pump",
            Self::CirclePump => "Circulation Pump",
            Self::OutletValve => "Outlet Valve",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitWrite {
    pub db: u16,
    pub byte: u32,
    pub bit: u8,
    pub value: bool,
}

impl BitWrite {
    pub const fn address(self) -> String {
        // Addresses used by the C# reference are all DB1.
        String::new()
    }
}

/// The reference writes one momentary start/stop bit high and immediately low.
/// `state` is the new toggle state: true selects the start bit, false the stop bit.
pub fn control_pulse(point: ControlPoint, state: bool) -> [BitWrite; 2] {
    let bit = if state {
        point.start_bit()
    } else {
        point.stop_bit()
    };
    let address = BitWrite {
        db: DB_NUMBER,
        byte: point.db_byte(),
        bit,
        value: true,
    };
    [
        address,
        BitWrite {
            value: false,
            ..address
        },
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistedSample {
    pub pressure_in: f32,
    pub pressure_out: f32,
    pub temp_in: f32,
    pub temp_out: f32,
    pub pressure_boiler: f32,
    pub level_boiler: f32,
    pub temp_boiler: f32,
    pub level_tank: f32,
}

impl From<&PlcData> for PersistedSample {
    fn from(data: &PlcData) -> Self {
        Self {
            pressure_in: data.pressure_in,
            pressure_out: data.pressure_out,
            temp_in: data.temp_in,
            temp_out: data.temp_out,
            pressure_boiler: data.pressure_boiler,
            level_boiler: data.level_boiler,
            temp_boiler: data.temp_boiler,
            level_tank: data.level_tank,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistorySample {
    pub insert_time: String,
    pub pressure_in: String,
    pub pressure_out: String,
    pub temp_in: String,
    pub temp_out: String,
    pub pressure_boiler: String,
    pub level_boiler: String,
    pub temp_boiler: String,
    pub level_tank: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Operator,
    Engineer,
    Administrator,
}

impl Role {
    pub const ALL: [Self; 3] = [Self::Operator, Self::Engineer, Self::Administrator];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Operator => "Operator",
            Self::Engineer => "Engineer",
            Self::Administrator => "Administrator",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|role| role.as_str().eq_ignore_ascii_case(value))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub login_id: i32,
    pub login_name: String,
    pub login_pwd: String,
    pub role_name: String,
}

/// Reproduces the reference's wall-clock second comparison, including its
/// minute-wrap cases. Despite the C# comment saying "every minute", the code
/// persists once at each second boundary.
#[derive(Clone, Copy, Debug)]
pub struct SaveSchedule {
    last_second: u32,
}

impl SaveSchedule {
    pub const fn new(initial_second: u32) -> Self {
        Self {
            last_second: initial_second % 60,
        }
    }

    pub fn observe(&mut self, current_second: u32) -> bool {
        let current = current_second % 60;
        let delta = current as i32 - self.last_second as i32;
        self.last_second = current;
        delta == 1 || delta == -59
    }
}

pub fn format_f1(value: f32) -> String {
    if value.is_nan() {
        "NaN".into()
    } else if value == f32::INFINITY {
        "Infinity".into()
    } else if value == f32::NEG_INFINITY {
        "-Infinity".into()
    } else {
        format!("{value:.1}")
    }
}

fn bit(byte: u8, bit: u8) -> bool {
    byte & (1 << bit) != 0
}

fn real(bytes: &[u8], offset: usize) -> f32 {
    f32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector() -> [u8; 36] {
        let mut bytes = [0_u8; 36];
        bytes[0] = 0x15; // feed bit 0, gas bit 2 and outlet valve bit 4
        bytes[1] = 0xFF; // not part of the reference contract
        bytes[2] = 0x01; // system state
        bytes[3] = 0xFF; // not part of the reference contract
        bytes[4..8].copy_from_slice(&1.25_f32.to_be_bytes());
        bytes[8..12].copy_from_slice(&(-2.5_f32).to_be_bytes());
        bytes[12..16].copy_from_slice(&3.5_f32.to_be_bytes());
        bytes[16..20].copy_from_slice(&4.5_f32.to_be_bytes());
        bytes[20..24].copy_from_slice(&5.5_f32.to_be_bytes());
        bytes[24..28].copy_from_slice(&6.5_f32.to_be_bytes());
        bytes[28..32].copy_from_slice(&7.5_f32.to_be_bytes());
        bytes[32..36].copy_from_slice(&8.5_f32.to_be_bytes());
        bytes
    }

    #[test]
    fn decodes_the_exact_reference_layout() {
        let data = PlcData::decode_db1(&vector()).unwrap();
        assert!(data.feed_pump_state);
        assert!(!data.add_pump_state);
        assert!(data.air_pump_state);
        assert!(!data.circle_pump_state);
        assert!(data.out_valve_state);
        assert!(data.system_state);
        assert_eq!(data.pressure_in, 1.25);
        assert_eq!(data.pressure_out, -2.5);
        assert_eq!(data.temp_in, 3.5);
        assert_eq!(data.temp_out, 4.5);
        assert_eq!(data.pressure_boiler, 5.5);
        assert_eq!(data.level_boiler, 6.5);
        assert_eq!(data.temp_boiler, 7.5);
        assert_eq!(data.level_tank, 8.5);
    }

    #[test]
    fn rejects_every_length_other_than_36() {
        assert_eq!(
            PlcData::decode_db1(&[0; 35]).unwrap_err(),
            PlcDecodeError::InvalidLength { actual: 35 }
        );
        assert!(PlcData::decode_db1(&[0; 37]).is_err());
    }

    #[test]
    fn control_sequences_match_all_reference_addresses_and_order() {
        let expected = [
            (ControlPoint::FeedPump, 100, 0, 1),
            (ControlPoint::AddPump, 100, 2, 3),
            (ControlPoint::AirPump, 100, 4, 5),
            (ControlPoint::CirclePump, 100, 6, 7),
            (ControlPoint::OutletValve, 101, 0, 1),
        ];
        for (point, byte, start, stop) in expected {
            assert_eq!(control_pulse(point, true)[0].bit, start);
            assert_eq!(control_pulse(point, false)[0].bit, stop);
            for state in [true, false] {
                let pulse = control_pulse(point, state);
                assert_eq!(
                    pulse.map(|write| (write.db, write.byte, write.bit, write.value)),
                    [
                        (1, byte, if state { start } else { stop }, true),
                        (1, byte, if state { start } else { stop }, false),
                    ]
                );
            }
        }
    }

    #[test]
    fn save_schedule_preserves_reference_cadence_and_wrap() {
        let mut schedule = SaveSchedule::new(59);
        assert!(schedule.observe(0));
        assert!(!schedule.observe(0));
        assert!(schedule.observe(1));
        assert!(!schedule.observe(3));
        assert!(schedule.observe(4));
    }

    #[test]
    fn display_format_preserves_special_values() {
        // Verified with .NET: ((Single)1.25).ToString("f1") is "1.2"
        assert_eq!(format_f1(1.25), "1.2");
        assert_eq!(format_f1(f32::NAN), "NaN");
        assert_eq!(format_f1(f32::INFINITY), "Infinity");
        assert_eq!(format_f1(f32::NEG_INFINITY), "-Infinity");
    }
}
