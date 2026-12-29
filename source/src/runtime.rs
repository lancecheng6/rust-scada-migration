use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use chrono::{Local, NaiveDateTime, Timelike};
use s7comm::server::Memory;
use thiserror::Error;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, Interval, MissedTickBehavior};

use crate::config::PlcConfig;
use crate::database::Repository;
use crate::domain::{ControlPoint, PersistedSample, PlcData, SaveSchedule, User};
use crate::plc::{PlcIo, S7PlcClient};

pub const POLL_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Clone, Debug)]
pub enum Command {
    Start {
        config: PlcConfig,
    },
    Stop,
    Control {
        point: ControlPoint,
        state: bool,
    },
    QueryUsers {
        request_id: u64,
    },
    Authenticate {
        request_id: u64,
        login_name: String,
        password: String,
    },
    AddUser {
        request_id: u64,
        user: User,
    },
    ModifyUser {
        request_id: u64,
        user: User,
    },
    DeleteUser {
        request_id: u64,
        login_id: i32,
    },
    QueryHistory {
        request_id: u64,
        start: NaiveDateTime,
        end: NaiveDateTime,
    },
    Shutdown,
}

pub type DbResult<T> = Result<T, String>;

#[derive(Clone, Debug)]
pub enum Event {
    Started,
    Stopped,
    Data(PlcData),
    ReadInterrupted(String),
    ControlFinished {
        point: ControlPoint,
        state: bool,
        result: DbResult<()>,
    },
    Users {
        request_id: u64,
        result: DbResult<Vec<User>>,
    },
    Authenticated {
        request_id: u64,
        result: DbResult<Option<User>>,
    },
    UserAdded {
        request_id: u64,
        result: DbResult<u64>,
    },
    UserModified {
        request_id: u64,
        result: DbResult<u64>,
    },
    UserDeleted {
        request_id: u64,
        result: DbResult<u64>,
    },
    History {
        request_id: u64,
        result: DbResult<Vec<crate::domain::HistorySample>>,
    },
    Fatal(String),
}

pub struct BackendHandle {
    commands: UnboundedSender<Command>,
    events: UnboundedReceiver<Event>,
    thread: Option<JoinHandle<()>>,
}

impl BackendHandle {
    pub fn send(&self, command: Command) -> Result<(), BackendError> {
        self.commands
            .send(command)
            .map_err(|_| BackendError::Stopped)
    }

    pub fn try_recv(&mut self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub fn shutdown(mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for BackendHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("SCADA background worker has stopped")]
    Stopped,
}

pub fn start(
    repository: Arc<dyn Repository>,
    simulator: Option<Memory>,
    allow_real_plc_writes: bool,
) -> BackendHandle {
    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let thread = std::thread::Builder::new()
        .name("scada-runtime".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(worker(
                    repository,
                    simulator,
                    allow_real_plc_writes,
                    command_rx,
                    event_tx.clone(),
                )),
                Err(error) => {
                    let _ = event_tx.send(Event::Fatal(format!(
                        "failed to start async runtime: {error}"
                    )));
                }
            }
        })
        .expect("spawn scada runtime thread");
    BackendHandle {
        commands: command_tx,
        events: event_rx,
        thread: Some(thread),
    }
}

struct Polling {
    interval: Interval,
    schedule: SaveSchedule,
}

impl Polling {
    fn new(second: u32) -> Self {
        let mut interval = tokio::time::interval_at(Instant::now() + POLL_INTERVAL, POLL_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Self {
            interval,
            schedule: SaveSchedule::new(second),
        }
    }
}

async fn worker(
    repository: Arc<dyn Repository>,
    simulator: Option<Memory>,
    allow_real_plc_writes: bool,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<Event>,
) {
    let (plc_override, simulator_task) = match simulator {
        Some(memory) => match s7comm::server::Server::bind("127.0.0.1:0", memory).await {
            Ok(server) => {
                let address = match server.local_addr() {
                    Ok(address) => Some(address),
                    Err(error) => {
                        let _ = events.send(Event::Fatal(format!(
                            "failed to inspect PLC simulator address: {error}"
                        )));
                        None
                    }
                };
                let task = tokio::spawn(async move {
                    let _ = server.run().await;
                });
                (address, Some(task))
            }
            Err(error) => {
                let _ = events.send(Event::Fatal(format!(
                    "failed to bind PLC simulator: {error}"
                )));
                (None, None)
            }
        },
        None => (None, None),
    };

    let mut plc: Option<S7PlcClient> = None;
    let allow_writes = simulator_task.is_some() || allow_real_plc_writes;
    let mut polling: Option<Polling> = None;

    loop {
        let tick = async {
            if let Some(polling) = polling.as_mut() {
                polling.interval.tick().await;
            } else {
                futures_util::future::pending::<()>().await;
            }
        };

        tokio::select! {
            _ = tick => {
                let Some(client) = plc.as_mut() else {
                    polling = None;
                    continue;
                };
                match client.read_db1().await {
                    Ok(data) => {
                        let _ = events.send(Event::Data(data));
                        let save_due = polling
                            .as_mut()
                            .map(|p| p.schedule.observe(Local::now().second()))
                            .unwrap_or(false);
                        if save_due {
                            let sample = PersistedSample::from(&data);
                            if let Err(error) = repository.add_sample(Local::now().naive_local(), &sample).await {
                                polling = None;
                                let _ = events.send(Event::ReadInterrupted(error.to_string()));
                            }
                        }
                    }
                    Err(error) => {
                        // The C# timer disables itself and reports the exception,
                        // but retains the S7 connection object until System Stop.
                        polling = None;
                        let _ = events.send(Event::ReadInterrupted(error.to_string()));
                    }
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { break; };
                match command {
                    Command::Start { config } => {
                        if plc.is_none() {
                            let result = match plc_override {
                                Some(address) => S7PlcClient::connect_at(address, &config, allow_writes).await,
                                None => S7PlcClient::connect(&config, allow_writes).await,
                            };
                            match result {
                                Ok(client) => plc = Some(client),
                                Err(error) => {
                                    let _ = events.send(Event::ReadInterrupted(error.to_string()));
                                    continue;
                                }
                            }
                        }
                        polling = Some(Polling::new(Local::now().second()));
                        let _ = events.send(Event::Started);
                    }
                    Command::Stop => {
                        polling = None;
                        plc = None; // dropping the S7 client performs the disconnect
                        let _ = events.send(Event::Stopped);
                    }
                    Command::Control { point, state } => {
                        let result = match plc.as_mut() {
                            Some(client) => client.control(point, state).await.map_err(|error| error.to_string()),
                            None => Err("PLC Not Connected".into()),
                        };
                        let _ = events.send(Event::ControlFinished { point, state, result });
                    }
                    Command::QueryUsers { request_id } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.query_users().await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::Users { request_id, result });
                        });
                    }
                    Command::Authenticate { request_id, login_name, password } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.authenticate(&login_name, &password).await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::Authenticated { request_id, result });
                        });
                    }
                    Command::AddUser { request_id, user } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.add_user(&user).await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::UserAdded { request_id, result });
                        });
                    }
                    Command::ModifyUser { request_id, user } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.modify_user(&user).await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::UserModified { request_id, result });
                        });
                    }
                    Command::DeleteUser { request_id, login_id } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.delete_user(login_id).await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::UserDeleted { request_id, result });
                        });
                    }
                    Command::QueryHistory { request_id, start, end } => {
                        let repo = Arc::clone(&repository);
                        let tx = events.clone();
                        tokio::spawn(async move {
                            let result = repo.query_history(start, end).await.map_err(|e| e.to_string());
                            let _ = tx.send(Event::History { request_id, result });
                        });
                    }
                    Command::Shutdown => break,
                }
            }
        }
    }

    if let Some(task) = simulator_task {
        task.abort();
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;
    use crate::database::{DbError, MemoryRepository, Repository};
    use crate::domain::{HistorySample, PersistedSample, Role, User};
    use s7comm::Area;
    use tokio::time::timeout;

    fn memory_plc() -> Memory {
        let memory = Memory::new();
        memory.add_db(1, 256);
        let mut bytes = [0_u8; 36];
        bytes[0] = 0x05;
        bytes[2] = 1;
        bytes[4..8].copy_from_slice(&12.5_f32.to_be_bytes());
        memory.write(Area::DataBlock(1), 0, &bytes).unwrap();
        memory
    }

    #[derive(Clone)]
    struct FailingSampleRepository {
        inner: MemoryRepository,
    }

    #[async_trait]
    impl Repository for FailingSampleRepository {
        async fn query_users(&self) -> Result<Vec<User>, DbError> {
            self.inner.query_users().await
        }

        async fn authenticate(&self, name: &str, password: &str) -> Result<Option<User>, DbError> {
            self.inner.authenticate(name, password).await
        }

        async fn add_user(&self, user: &User) -> Result<u64, DbError> {
            self.inner.add_user(user).await
        }

        async fn modify_user(&self, user: &User) -> Result<u64, DbError> {
            self.inner.modify_user(user).await
        }

        async fn delete_user(&self, login_id: i32) -> Result<u64, DbError> {
            self.inner.delete_user(login_id).await
        }

        async fn add_sample(
            &self,
            _insert_time: NaiveDateTime,
            _sample: &PersistedSample,
        ) -> Result<bool, DbError> {
            Err(DbError::Operation("fixture write failure".into()))
        }

        async fn query_history(
            &self,
            start: NaiveDateTime,
            end: NaiveDateTime,
        ) -> Result<Vec<HistorySample>, DbError> {
            self.inner.query_history(start, end).await
        }
    }

    #[tokio::test]
    async fn vertical_slice_reads_simulator_and_emits_domain_data() {
        let memory = memory_plc();
        let repo = Arc::new(MemoryRepository::new(vec![User {
            login_id: 10000,
            login_name: "fixture".into(),
            login_pwd: "test-pass".into(),
            role_name: Role::Administrator.as_str().into(),
        }]));
        let mut backend = start(repo, Some(memory), false);
        backend
            .send(Command::Start {
                config: PlcConfig::default(),
            })
            .unwrap();
        let mut started = false;
        let event = timeout(Duration::from_secs(3), async {
            loop {
                let event = backend.events.recv().await.unwrap();
                if matches!(event, Event::Started) {
                    started = true;
                }
                if matches!(event, Event::Data(_)) {
                    break event;
                }
            }
        })
        .await
        .unwrap();
        assert!(started);
        let Event::Data(data) = event else {
            unreachable!()
        };
        assert!(data.feed_pump_state);
        assert!(data.air_pump_state);
        assert!(data.system_state);
        assert_eq!(data.pressure_in, 12.5);
        backend.send(Command::Stop).unwrap();
        backend.shutdown();
    }

    #[tokio::test]
    async fn invalid_endpoint_is_reported_as_a_start_failure() {
        let repo = Arc::new(MemoryRepository::new(Vec::new()));
        let mut backend = start(repo, None, false);
        backend
            .send(Command::Start {
                config: PlcConfig {
                    ip_address: "not-an-ip".into(),
                    ..PlcConfig::default()
                },
            })
            .unwrap();
        let event = timeout(Duration::from_secs(2), backend.events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(event, Event::ReadInterrupted(message) if message.contains("invalid IP address"))
        );
        backend.shutdown();
    }

    #[tokio::test]
    async fn sample_write_failure_stops_polling_but_retains_the_session_for_control_and_stop() {
        let repo = Arc::new(FailingSampleRepository {
            inner: MemoryRepository::new(Vec::new()),
        });
        let mut backend = start(repo, Some(memory_plc()), false);
        backend
            .send(Command::Start {
                config: PlcConfig::default(),
            })
            .unwrap();

        let interrupted = timeout(Duration::from_secs(3), async {
            loop {
                if let Event::ReadInterrupted(message) = backend.events.recv().await.unwrap() {
                    break message;
                }
            }
        })
        .await
        .unwrap();
        assert!(interrupted.contains("fixture write failure"));

        // No ticker remains active after persistence fails.
        assert!(
            timeout(Duration::from_millis(350), backend.events.recv())
                .await
                .is_err()
        );

        // Golden keeps the connection object after the timer stops, so control still uses it.
        backend
            .send(Command::Control {
                point: ControlPoint::FeedPump,
                state: true,
            })
            .unwrap();
        let event = timeout(Duration::from_secs(1), backend.events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            event,
            Event::ControlFinished {
                point: ControlPoint::FeedPump,
                state: true,
                result: Ok(())
            }
        ));

        backend.send(Command::Stop).unwrap();
        let event = timeout(Duration::from_secs(1), backend.events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(event, Event::Stopped));
        backend.shutdown();
    }
}
