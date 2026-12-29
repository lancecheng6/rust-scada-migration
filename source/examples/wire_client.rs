use std::env;
use std::net::SocketAddr;

use rust_scada::config::{CpuType, PlcConfig};
use rust_scada::domain::ControlPoint;
use rust_scada::plc::{PlcIo, S7PlcClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let address = args
        .windows(2)
        .find_map(|pair| (pair[0] == "--address").then(|| pair[1].as_str()))
        .unwrap_or("127.0.0.1:1103")
        .parse::<SocketAddr>()?;
    let config = PlcConfig {
        ip_address: "127.0.0.1".into(),
        cpu_type: CpuType::S7200Smart,
        rack: 0,
        slot: 0,
    };
    let mut plc = S7PlcClient::connect_at(address, &config, true).await?;
    let data = plc.read_db1().await?;
    assert_eq!(data.pressure_in, 4.8);
    for point in ControlPoint::ALL {
        plc.control(point, true).await?;
        plc.control(point, false).await?;
    }
    Ok(())
}
