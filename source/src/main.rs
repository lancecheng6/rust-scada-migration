use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use rust_scada::app::{LaunchConfig, ScadaApp, configure};
use rust_scada::database::{MemoryRepository, MssqlRepository, Repository};
use rust_scada::domain::User;
use rust_scada::runtime;
use s7comm::Area;
use s7comm::server::Memory;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let simulated = args.iter().any(|arg| arg == "--simulate");
    let enable_real_writes = args.iter().any(|arg| arg == "--enable-plc-writes");
    let autostart = args.iter().any(|arg| arg == "--autostart");
    let config_path = argument_value(&args, "--config")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("PLCinfo.ini"));
    let plc_config = match rust_scada::config::read_plc_config(&config_path) {
        Ok(config) => config,
        Err(_) if simulated && !config_path.exists() => Default::default(),
        Err(error) => {
            eprintln!(
                "Failed to load PLC configuration '{}': {error}",
                config_path.display()
            );
            std::process::exit(2);
        }
    };

    let (repository, simulator): (Arc<dyn Repository>, Option<Memory>) = if simulated {
        let password = match std::env::var("SCADA_SIM_PASSWORD") {
            Ok(value) if !value.is_empty() => value,
            _ => {
                eprintln!(
                    "--simulate requires SCADA_SIM_PASSWORD so no fixture credential is embedded in the binary"
                );
                std::process::exit(2);
            }
        };
        let users = vec![User {
            login_id: 10000,
            login_name: "FixtureAdmin".into(),
            login_pwd: password,
            role_name: "Administrator".into(),
        }];
        (
            Arc::new(MemoryRepository::new(users)),
            Some(simulator_memory()),
        )
    } else {
        let connection_string = match std::env::var("SCADA_DB_CONNECTION") {
            Ok(value) if !value.trim().is_empty() => value,
            _ => {
                eprintln!("Set SCADA_DB_CONNECTION to a SQL Server ADO-style connection string");
                std::process::exit(2);
            }
        };
        (Arc::new(MssqlRepository::new(connection_string)), None)
    };

    let read_only = !simulated && !enable_real_writes;
    let launch = LaunchConfig {
        config_path,
        plc_config,
        simulated,
        read_only,
        autostart,
    };
    let backend = runtime::start(repository, simulator, enable_real_writes);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Clean Energy Heating SCADA")
            .with_inner_size([1422.0, 1000.0])
            .with_min_inner_size([1040.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Clean Energy Heating SCADA",
        options,
        Box::new(move |cc| {
            configure(cc);
            Ok(Box::new(ScadaApp::new(backend, launch)))
        }),
    )
}

fn argument_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find_map(|window| (window[0] == name).then(|| window[1].clone()))
}

fn simulator_memory() -> Memory {
    let memory = Memory::new();
    memory.add_db(1, 256);
    let mut bytes = [0_u8; 36];
    bytes[0] = 0b0000_0011; // inlet and make-up pumps running
    bytes[2] = 1; // system state
    for (index, value) in [4.8_f32, 4.2, 21.5, 48.2, 3.6, 62.0, 66.4, 73.0]
        .into_iter()
        .enumerate()
    {
        let start = 4 + index * 4;
        bytes[start..start + 4].copy_from_slice(&value.to_be_bytes());
    }
    memory.write(Area::DataBlock(1), 0, &bytes).unwrap();
    memory
}
