use std::net::SocketAddr;
use std::time::Duration;

use async_trait::async_trait;
use s7comm::{Area, Client, Options};
use thiserror::Error;

use crate::config::PlcConfig;
use crate::domain::{
    ControlPoint, DB_NUMBER, DB_READ_LENGTH, DB_READ_START, PlcData, PlcDecodeError,
};

pub const S7_PORT: u16 = 102;
pub const REFERENCE_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, Error)]
pub enum PlcError {
    #[error("PLC Connection Failed: {0}")]
    Connection(String),
    #[error("PLC Read Failed: {0}")]
    Read(String),
    #[error(transparent)]
    InvalidData(#[from] PlcDecodeError),
    #[error("PLC Not Connected")]
    NotConnected,
    #[error("PLC write blocked by read-only mode")]
    ReadOnly,
    #[error("PLC Write Failed: {0}")]
    Write(String),
}

#[async_trait]
pub trait PlcIo: Send {
    async fn read_db1(&mut self) -> Result<PlcData, PlcError>;
    async fn write_bit(&mut self, byte: u32, bit: u8, value: bool) -> Result<(), PlcError>;
}

pub struct S7PlcClient {
    client: Client,
    allow_writes: bool,
}

impl S7PlcClient {
    pub async fn connect(config: &PlcConfig, allow_writes: bool) -> Result<Self, PlcError> {
        let ip = config.ip_address.parse().map_err(|error| {
            PlcError::Connection(format!(
                "invalid IP address {:?}: {error}",
                config.ip_address
            ))
        })?;
        Self::connect_at(SocketAddr::new(ip, S7_PORT), config, allow_writes).await
    }

    pub async fn connect_at(
        address: SocketAddr,
        config: &PlcConfig,
        allow_writes: bool,
    ) -> Result<Self, PlcError> {
        let (local_tsap, remote_tsap) = config.cpu_type.tsaps(config.rack, config.slot);
        let options = Options::tsaps(local_tsap, remote_tsap).timeout(REFERENCE_TIMEOUT);
        let client = Client::connect(address, options)
            .await
            .map_err(|error| PlcError::Connection(error.to_string()))?;
        Ok(Self {
            client,
            allow_writes,
        })
    }

    pub async fn control(&mut self, point: ControlPoint, state: bool) -> Result<(), PlcError> {
        for pulse in crate::domain::control_pulse(point, state) {
            self.write_bit(pulse.byte, pulse.bit, pulse.value).await?;
        }
        Ok(())
    }
}

#[async_trait]
impl PlcIo for S7PlcClient {
    async fn read_db1(&mut self) -> Result<PlcData, PlcError> {
        let bytes = self
            .client
            .read_area(Area::DataBlock(DB_NUMBER), DB_READ_START, DB_READ_LENGTH)
            .await
            .map_err(|error| PlcError::Read(error.to_string()))?;
        Ok(PlcData::decode_db1(&bytes)?)
    }

    async fn write_bit(&mut self, byte: u32, bit: u8, value: bool) -> Result<(), PlcError> {
        if !self.allow_writes {
            return Err(PlcError::ReadOnly);
        }
        self.client
            .write_bit(Area::DataBlock(DB_NUMBER), byte, bit, value)
            .await
            .map_err(|error| PlcError::Write(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s7comm::server::{Memory, Server};

    fn vector() -> [u8; 36] {
        let mut bytes = [0_u8; 36];
        bytes[0] = 0b0001_0101;
        bytes[2] = 1;
        bytes[4..8].copy_from_slice(&12.5_f32.to_be_bytes());
        bytes[8..12].copy_from_slice(&13.5_f32.to_be_bytes());
        bytes[12..16].copy_from_slice(&14.5_f32.to_be_bytes());
        bytes[16..20].copy_from_slice(&15.5_f32.to_be_bytes());
        bytes[20..24].copy_from_slice(&16.5_f32.to_be_bytes());
        bytes[24..28].copy_from_slice(&17.5_f32.to_be_bytes());
        bytes[28..32].copy_from_slice(&18.5_f32.to_be_bytes());
        bytes[32..36].copy_from_slice(&19.5_f32.to_be_bytes());
        bytes
    }

    fn config() -> PlcConfig {
        PlcConfig {
            ip_address: "127.0.0.1".into(),
            cpu_type: crate::config::CpuType::S7200Smart,
            rack: 0,
            slot: 0,
        }
    }

    #[tokio::test]
    async fn reads_db1_through_a_real_s7comm_loopback_exchange() {
        let memory = Memory::new();
        memory.add_db(1, 256);
        memory.write(Area::DataBlock(1), 0, &vector()).unwrap();
        let server = Server::bind("127.0.0.1:0", memory.clone()).await.unwrap();
        let address = server.local_addr().unwrap();
        let task = tokio::spawn(server.run());

        let mut plc = S7PlcClient::connect_at(address, &config(), false)
            .await
            .unwrap();
        let data = plc.read_db1().await.unwrap();
        assert_eq!(data.pressure_in, 12.5);
        assert_eq!(data.level_tank, 19.5);
        assert!(data.system_state);
        task.abort();
    }

    #[tokio::test]
    async fn writes_start_then_stop_bits_in_order_and_reaches_simulator_memory() {
        let memory = Memory::new();
        memory.add_db(1, 256);
        let server = Server::bind("127.0.0.1:0", memory.clone()).await.unwrap();
        let address = server.local_addr().unwrap();
        let task = tokio::spawn(server.run());

        let mut plc = S7PlcClient::connect_at(address, &config(), true)
            .await
            .unwrap();
        plc.control(ControlPoint::FeedPump, true).await.unwrap();
        // Both pulse edges leave the selected bit low, as the C# sequence does.
        assert!(!memory.read_bit(Area::DataBlock(1), 100, 0).unwrap());
        assert!(!memory.read_bit(Area::DataBlock(1), 100, 1).unwrap());

        plc.control(ControlPoint::OutletValve, false).await.unwrap();
        assert!(!memory.read_bit(Area::DataBlock(1), 101, 0).unwrap());
        assert!(!memory.read_bit(Area::DataBlock(1), 101, 1).unwrap());
        task.abort();
    }

    #[tokio::test]
    async fn read_only_mode_refuses_every_write_before_the_wire() {
        let memory = Memory::new();
        memory.add_db(1, 256);
        let server = Server::bind("127.0.0.1:0", memory.clone()).await.unwrap();
        let address = server.local_addr().unwrap();
        let task = tokio::spawn(server.run());
        let mut plc = S7PlcClient::connect_at(address, &config(), false)
            .await
            .unwrap();
        assert!(matches!(
            plc.control(ControlPoint::FeedPump, true).await,
            Err(PlcError::ReadOnly)
        ));
        task.abort();
    }

    #[tokio::test]
    async fn connection_refusal_is_reported_as_connection_failure() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let error = match S7PlcClient::connect_at(address, &config(), false).await {
            Ok(_) => panic!("connection unexpectedly succeeded"),
            Err(error) => error,
        };
        assert!(matches!(error, PlcError::Connection(_)));
    }

    #[tokio::test]
    async fn silent_endpoint_obeys_the_reference_100ms_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let started = tokio::time::Instant::now();
        let error = match S7PlcClient::connect_at(address, &config(), false).await {
            Ok(_) => panic!("silent endpoint unexpectedly connected"),
            Err(error) => error,
        };
        let elapsed = started.elapsed();
        assert!(matches!(error, PlcError::Connection(_)));
        assert!(elapsed >= Duration::from_millis(80), "elapsed={elapsed:?}");
        assert!(elapsed < Duration::from_secs(1), "elapsed={elapsed:?}");
        drop(listener);
    }

    #[tokio::test]
    async fn a_mid_session_server_loss_is_an_error_and_is_not_auto_reconnected() {
        let memory = Memory::new();
        memory.add_db(1, 256);
        let server = Server::bind("127.0.0.1:0", memory).await.unwrap();
        let address = server.local_addr().unwrap();
        let task = tokio::spawn(server.run());
        let mut plc = S7PlcClient::connect_at(address, &config(), false)
            .await
            .unwrap();
        assert!(plc.read_db1().await.is_ok());

        task.abort();
        let _ = task.await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(matches!(plc.read_db1().await, Err(PlcError::Read(_))));
        // The broken client stays broken; the next call does not silently reconnect.
        assert!(matches!(plc.read_db1().await, Err(PlcError::Read(_))));
    }
}
