use std::fs;
use std::path::{Path, PathBuf};

use encoding_rs::{BIG5, GBK, UTF_8};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuType {
    S7200,
    Logo0Ba8,
    #[default]
    S7200Smart,
    S7300,
    S7400,
    S71200,
    S71500,
}

impl CpuType {
    pub const ALL: [Self; 7] = [
        Self::S7200,
        Self::Logo0Ba8,
        Self::S7200Smart,
        Self::S7300,
        Self::S7400,
        Self::S71200,
        Self::S71500,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::S7200 => "S7200",
            Self::Logo0Ba8 => "Logo0BA8",
            Self::S7200Smart => "S7200Smart",
            Self::S7300 => "S7300",
            Self::S7400 => "S7400",
            Self::S71200 => "S71200",
            Self::S71500 => "S71500",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|cpu| cpu.as_str().eq_ignore_ascii_case(value.trim()))
    }

    /// S7.Net 0.17.0's `TsapPair.GetDefaultTsapPair` values. The local TSAP is
    /// the high byte first as S7Comm encodes it on the wire.
    pub const fn tsaps(self, rack: i16, slot: i16) -> (u16, u16) {
        match self {
            Self::S7200 => (0x1000, 0x1001),
            Self::Logo0Ba8 => (0x0100, 0x0102),
            _ => {
                let low = ((rack as u16 & 0x07) << 5) | (slot as u16 & 0x1f);
                (0x0100, 0x0300 | low)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlcConfig {
    pub ip_address: String,
    pub cpu_type: CpuType,
    pub rack: i16,
    pub slot: i16,
}

impl Default for PlcConfig {
    fn default() -> Self {
        Self {
            ip_address: "127.0.0.1".into(),
            cpu_type: CpuType::S7200Smart,
            rack: 0,
            slot: 0,
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read PLC configuration: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid CPU type: {0}")]
    InvalidCpu(String),
    #[error("invalid rack value: {0}")]
    InvalidRack(String),
    #[error("invalid slot value: {0}")]
    InvalidSlot(String),
    #[error("failed to encode PLC configuration as Big5")]
    Encoding,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    section: String,
    key: String,
    value: String,
}

pub fn read_plc_config(path: &Path) -> Result<PlcConfig, ConfigError> {
    let bytes = fs::read(path)?;
    let entries = parse_ini(&decode_ini(&bytes));
    let section_names = ["PLC信息", "PLC資訊"];
    let find = |keys: &[&str]| {
        section_names.iter().find_map(|section| {
            keys.iter().find_map(|key| {
                entries
                    .iter()
                    .find(|entry| entry.section == *section && entry.key == *key)
                    .map(|entry| entry.value.clone())
            })
        })
    };

    let ip = find(&["IP位址"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "127.0.0.1".into());
    let cpu_text = find(&["CPU類型"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "S7200Smart".into());
    let rack_text = find(&["機架號"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "0".into());
    let slot_text = find(&["插槽號"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "0".into());

    let cpu_type =
        CpuType::parse(&cpu_text).ok_or_else(|| ConfigError::InvalidCpu(cpu_text.clone()))?;
    let rack = parse_i16(&rack_text).ok_or(ConfigError::InvalidRack(rack_text))?;
    let slot = parse_i16(&slot_text).ok_or(ConfigError::InvalidSlot(slot_text))?;

    Ok(PlcConfig {
        ip_address: ip,
        cpu_type,
        rack,
        slot,
    })
}

pub fn write_plc_config(path: &Path, config: &PlcConfig) -> Result<(), ConfigError> {
    // S7.Net's INI keys were Big5. Keeping that encoding lets the unchanged C#
    // reference and the Rust application share the same file.
    let mut text = format!(
        "[PLC資訊]\r\nIP位址={}\r\nCPU類型={}\r\n機架號={}\r\n插槽號={}\r\n",
        config.ip_address,
        config.cpu_type.as_str(),
        config.rack,
        config.slot
    );
    if !text.ends_with("\r\n") {
        text.push_str("\r\n");
    }
    let (encoded, _, had_errors) = BIG5.encode(&text);
    if had_errors {
        return Err(ConfigError::Encoding);
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = temporary_path(path);
    fs::write(&temporary, encoded.as_ref())?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

fn parse_i16(value: &str) -> Option<i16> {
    value.trim().parse::<i16>().ok()
}

fn decode_ini(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let words: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16_lossy(&words);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        let words: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16_lossy(&words);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let (text, _, had_errors) = BIG5.decode(bytes);
    if !had_errors {
        return text.into_owned();
    }
    let (text, _, _) = GBK.decode(bytes);
    let _ = UTF_8;
    text.into_owned()
}

fn parse_ini(text: &str) -> Vec<Entry> {
    let mut section = String::new();
    let mut result = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            result.push(Entry {
                section: section.clone(),
                key: key.trim().to_owned(),
                value: value.trim().to_owned(),
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_legacy_big5_file() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/PLCinfo-legacy.ini"
        ));
        let config = read_plc_config(path).unwrap();
        assert_eq!(config.ip_address, "192.168.2.150");
        assert_eq!(config.cpu_type, CpuType::S7200Smart);
        assert_eq!((config.rack, config.slot), (0, 0));
    }

    #[test]
    fn writes_big5_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PLCinfo.ini");
        let expected = PlcConfig {
            ip_address: "192.0.2.10".into(),
            cpu_type: CpuType::S71200,
            rack: 1,
            slot: 2,
        };
        write_plc_config(&path, &expected).unwrap();
        assert_eq!(read_plc_config(&path).unwrap(), expected);
        let bytes = fs::read(path).unwrap();
        let (text, _, _) = BIG5.decode(&bytes);
        assert!(text.contains("機架號=1"));
    }

    #[test]
    fn tsap_vectors_match_s7netplus_0_17() {
        assert_eq!(CpuType::S7200.tsaps(1, 2), (0x1000, 0x1001));
        assert_eq!(CpuType::Logo0Ba8.tsaps(1, 2), (0x0100, 0x0102));
        assert_eq!(CpuType::S7200Smart.tsaps(0, 0), (0x0100, 0x0300));
        assert_eq!(CpuType::S7200Smart.tsaps(0, 1), (0x0100, 0x0301));
        assert_eq!(CpuType::S7300.tsaps(1, 2), (0x0100, 0x0322));
    }

    #[test]
    fn rejects_values_outside_int16() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PLCinfo.ini");
        fs::write(
            &path,
            "[PLC信息]\nIP位址=127.0.0.1\nCPU類型=S7200Smart\n機架號=40000\n插槽號=0\n",
        )
        .unwrap();
        assert!(matches!(
            read_plc_config(&path),
            Err(ConfigError::InvalidRack(_))
        ));
    }
}
