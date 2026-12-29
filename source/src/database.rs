use std::sync::Arc;

use async_trait::async_trait;
use chrono::NaiveDateTime;
use thiserror::Error;
use tiberius::{Client, Config, QueryStream, Row};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::domain::{HistorySample, PersistedSample, User};

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQL connection failed: {0}")]
    Connection(String),
    #[error("SQL operation failed: {0}")]
    Operation(String),
    #[error("invalid stored {column}: {value}")]
    InvalidColumn { column: &'static str, value: String },
}

#[async_trait]
pub trait Repository: Send + Sync {
    async fn query_users(&self) -> Result<Vec<User>, DbError>;
    async fn authenticate(&self, login_name: &str, password: &str)
    -> Result<Option<User>, DbError>;
    async fn add_user(&self, user: &User) -> Result<u64, DbError>;
    async fn modify_user(&self, user: &User) -> Result<u64, DbError>;
    async fn delete_user(&self, login_id: i32) -> Result<u64, DbError>;
    async fn add_sample(
        &self,
        insert_time: NaiveDateTime,
        sample: &PersistedSample,
    ) -> Result<bool, DbError>;
    async fn query_history(
        &self,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Result<Vec<HistorySample>, DbError>;
}

pub struct MssqlRepository {
    connection_string: String,
}

impl MssqlRepository {
    pub fn new(connection_string: impl Into<String>) -> Self {
        Self {
            connection_string: connection_string.into(),
        }
    }

    async fn connect(&self) -> Result<Client<Compat<TcpStream>>, DbError> {
        let config = Config::from_ado_string(&self.connection_string)
            .map_err(|error| DbError::Connection(error.to_string()))?;
        let tcp = TcpStream::connect(config.get_addr())
            .await
            .map_err(|error| DbError::Connection(error.to_string()))?;
        tcp.set_nodelay(true)
            .map_err(|error| DbError::Connection(error.to_string()))?;
        Client::connect(config, tcp.compat_write())
            .await
            .map_err(|error| DbError::Connection(error.to_string()))
    }

    async fn rows(query: QueryStream<'_>) -> Result<Vec<Row>, DbError> {
        query
            .into_first_result()
            .await
            .map_err(|error| DbError::Operation(error.to_string()))
    }
}

#[async_trait]
impl Repository for MssqlRepository {
    async fn query_users(&self) -> Result<Vec<User>, DbError> {
        let mut client = self.connect().await?;
        let rows = Self::rows(
            client
                .query(
                    "Select LoginId,LoginName,LoginPwd,RoleName from SysAdmin",
                    &[],
                )
                .await
                .map_err(|error| DbError::Operation(error.to_string()))?,
        )
        .await?;
        Ok(rows
            .into_iter()
            .map(user_from_row)
            .collect::<Result<Vec<_>, _>>()?)
    }

    async fn authenticate(
        &self,
        login_name: &str,
        password: &str,
    ) -> Result<Option<User>, DbError> {
        let mut client = self.connect().await?;
        let rows = Self::rows(
            client
                .query(
                    "select LoginId, RoleName from SysAdmin where LoginName=@P1 and LoginPwd=@P2",
                    &[&login_name, &password],
                )
                .await
                .map_err(|error| DbError::Operation(error.to_string()))?,
        )
        .await?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        Ok(Some(User {
            login_id: row.get::<i32, _>(0).ok_or_else(|| DbError::InvalidColumn {
                column: "LoginId",
                value: "<null>".into(),
            })?,
            login_name: login_name.to_owned(),
            login_pwd: password.to_owned(),
            role_name: text(row, 1, "RoleName")?,
        }))
    }

    async fn add_user(&self, user: &User) -> Result<u64, DbError> {
        let mut client = self.connect().await?;
        let result = client
            .execute(
                "INSERT INTO SysAdmin(LoginName, LoginPwd, RoleName) VALUES(@P1, @P2, @P3)",
                &[&user.login_name, &user.login_pwd, &user.role_name],
            )
            .await
            .map_err(|error| DbError::Operation(error.to_string()))?;
        Ok(result.total())
    }

    async fn modify_user(&self, user: &User) -> Result<u64, DbError> {
        let mut client = self.connect().await?;
        let result = client
            .execute(
                "UPDATE SysAdmin SET LoginName=@P1, LoginPwd=@P2, RoleName=@P3 WHERE LoginId=@P4",
                &[
                    &user.login_name,
                    &user.login_pwd,
                    &user.role_name,
                    &user.login_id,
                ],
            )
            .await
            .map_err(|error| DbError::Operation(error.to_string()))?;
        Ok(result.total())
    }

    async fn delete_user(&self, login_id: i32) -> Result<u64, DbError> {
        let mut client = self.connect().await?;
        let result = client
            .execute("Delete from SysAdmin where LoginId=@P1", &[&login_id])
            .await
            .map_err(|error| DbError::Operation(error.to_string()))?;
        Ok(result.total())
    }

    async fn add_sample(
        &self,
        insert_time: NaiveDateTime,
        sample: &PersistedSample,
    ) -> Result<bool, DbError> {
        let mut client = self.connect().await?;
        let insert_time = insert_time.format("%Y-%m-%d %H:%M:%S").to_string();
        let pressure_in = sample.pressure_in.to_string();
        let pressure_out = sample.pressure_out.to_string();
        let temp_in = sample.temp_in.to_string();
        let temp_out = sample.temp_out.to_string();
        let pressure_boiler = sample.pressure_boiler.to_string();
        let level_boiler = sample.level_boiler.to_string();
        let temp_boiler = sample.temp_boiler.to_string();
        let level_tank = sample.level_tank.to_string();
        let result = client
            .execute(
                "Insert into ActualData(InsertTime,PressureIn,PressureOut,TempIn,TempOut,PressureBoiler,LevelBoiler,TempBoiler,LevelTank) values (@P1,@P2,@P3,@P4,@P5,@P6,@P7,@P8,@P9)",
                &[
                    &insert_time,
                    &pressure_in,
                    &pressure_out,
                    &temp_in,
                    &temp_out,
                    &pressure_boiler,
                    &level_boiler,
                    &temp_boiler,
                    &level_tank,
                ],
            )
            .await
            .map_err(|error| DbError::Operation(error.to_string()))?;
        Ok(result.total() == 1)
    }

    async fn query_history(
        &self,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Result<Vec<HistorySample>, DbError> {
        let mut client = self.connect().await?;
        let rows = Self::rows(
            client
                .query(
                    "SELECT InsertTime,PressureIn,PressureOut,TempIn,TempOut,PressureBoiler,LevelBoiler,TempBoiler,LevelTank from ActualData where InsertTime between @P1 AND @P2",
                    &[&start, &end],
                )
                .await
                .map_err(|error| DbError::Operation(error.to_string()))?,
        )
        .await?;
        rows.into_iter()
            .map(|row| {
                let time =
                    row.get::<NaiveDateTime, _>(0)
                        .ok_or_else(|| DbError::InvalidColumn {
                            column: "InsertTime",
                            value: "<null>".into(),
                        })?;
                Ok(HistorySample {
                    insert_time: time.format("%Y-%m-%d %H:%M:%S").to_string(),
                    pressure_in: text(&row, 1, "PressureIn")?,
                    pressure_out: text(&row, 2, "PressureOut")?,
                    temp_in: text(&row, 3, "TempIn")?,
                    temp_out: text(&row, 4, "TempOut")?,
                    pressure_boiler: text(&row, 5, "PressureBoiler")?,
                    level_boiler: text(&row, 6, "LevelBoiler")?,
                    temp_boiler: text(&row, 7, "TempBoiler")?,
                    level_tank: text(&row, 8, "LevelTank")?,
                })
            })
            .collect()
    }
}

fn user_from_row(row: Row) -> Result<User, DbError> {
    Ok(User {
        login_id: row.get::<i32, _>(0).ok_or_else(|| DbError::InvalidColumn {
            column: "LoginId",
            value: "<null>".into(),
        })?,
        login_name: text(&row, 1, "LoginName")?,
        login_pwd: text(&row, 2, "LoginPwd")?,
        role_name: text(&row, 3, "RoleName")?,
    })
}

fn text(row: &Row, column: usize, name: &'static str) -> Result<String, DbError> {
    row.get::<&str, _>(column)
        .map(str::to_owned)
        .ok_or_else(|| DbError::InvalidColumn {
            column: name,
            value: "<null>".into(),
        })
}

#[derive(Clone, Debug)]
struct StoredSample {
    insert_time: NaiveDateTime,
    sample: PersistedSample,
}

#[derive(Debug)]
struct MemoryState {
    users: Vec<User>,
    next_user_id: i32,
    samples: Vec<StoredSample>,
}

#[derive(Clone)]
pub struct MemoryRepository {
    state: Arc<Mutex<MemoryState>>,
}

impl MemoryRepository {
    pub fn new(users: Vec<User>) -> Self {
        let next_user_id = users.iter().map(|user| user.login_id).max().unwrap_or(9999) + 1;
        Self {
            state: Arc::new(Mutex::new(MemoryState {
                users,
                next_user_id,
                samples: Vec::new(),
            })),
        }
    }

    pub async fn insert_historical_fixture(
        &self,
        insert_time: NaiveDateTime,
        sample: PersistedSample,
    ) {
        self.state.lock().await.samples.push(StoredSample {
            insert_time,
            sample,
        });
    }
}

#[async_trait]
impl Repository for MemoryRepository {
    async fn query_users(&self) -> Result<Vec<User>, DbError> {
        Ok(self.state.lock().await.users.clone())
    }

    async fn authenticate(
        &self,
        login_name: &str,
        password: &str,
    ) -> Result<Option<User>, DbError> {
        // SQL Server Express's default collation compares these varchar values
        // case-insensitively. Production queries keep the server's real collation.
        Ok(self
            .state
            .lock()
            .await
            .users
            .iter()
            .find(|user| {
                user.login_name.eq_ignore_ascii_case(login_name)
                    && user.login_pwd.eq_ignore_ascii_case(password)
            })
            .cloned())
    }

    async fn add_user(&self, user: &User) -> Result<u64, DbError> {
        let mut state = self.state.lock().await;
        let mut stored = user.clone();
        stored.login_id = state.next_user_id;
        state.next_user_id += 1;
        state.users.push(stored);
        Ok(1)
    }

    async fn modify_user(&self, user: &User) -> Result<u64, DbError> {
        let mut state = self.state.lock().await;
        let Some(stored) = state
            .users
            .iter_mut()
            .find(|item| item.login_id == user.login_id)
        else {
            return Ok(0);
        };
        *stored = user.clone();
        Ok(1)
    }

    async fn delete_user(&self, login_id: i32) -> Result<u64, DbError> {
        let mut state = self.state.lock().await;
        let before = state.users.len();
        state.users.retain(|user| user.login_id != login_id);
        Ok((state.users.len() != before) as u64)
    }

    async fn add_sample(
        &self,
        insert_time: NaiveDateTime,
        sample: &PersistedSample,
    ) -> Result<bool, DbError> {
        self.state.lock().await.samples.push(StoredSample {
            insert_time,
            sample: *sample,
        });
        Ok(true)
    }

    async fn query_history(
        &self,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Result<Vec<HistorySample>, DbError> {
        Ok(self
            .state
            .lock()
            .await
            .samples
            .iter()
            .filter(|stored| stored.insert_time >= start && stored.insert_time <= end)
            .map(|stored| HistorySample {
                insert_time: stored.insert_time.format("%Y-%m-%d %H:%M:%S").to_string(),
                pressure_in: stored.sample.pressure_in.to_string(),
                pressure_out: stored.sample.pressure_out.to_string(),
                temp_in: stored.sample.temp_in.to_string(),
                temp_out: stored.sample.temp_out.to_string(),
                pressure_boiler: stored.sample.pressure_boiler.to_string(),
                level_boiler: stored.sample.level_boiler.to_string(),
                temp_boiler: stored.sample.temp_boiler.to_string(),
                level_tank: stored.sample.level_tank.to_string(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn user(id: i32, name: &str, password: &str, role: &str) -> User {
        User {
            login_id: id,
            login_name: name.into(),
            login_pwd: password.into(),
            role_name: role.into(),
        }
    }

    fn sample() -> PersistedSample {
        PersistedSample {
            pressure_in: 1.0,
            pressure_out: 2.0,
            temp_in: 3.0,
            temp_out: 4.0,
            pressure_boiler: 5.0,
            level_boiler: 6.0,
            temp_boiler: 7.0,
            level_tank: 8.0,
        }
    }

    #[tokio::test]
    async fn user_crud_matches_query_after_each_mutation() {
        let repo =
            MemoryRepository::new(vec![user(10000, "fixture", "test-pass", "Administrator")]);
        let added = user(0, "operator", "test-two", "Operator");
        assert_eq!(repo.add_user(&added).await.unwrap(), 1);
        assert_eq!(repo.query_users().await.unwrap().len(), 2);

        let mut changed = repo.query_users().await.unwrap().pop().unwrap();
        changed.role_name = "Engineer".into();
        assert_eq!(repo.modify_user(&changed).await.unwrap(), 1);
        assert_eq!(
            repo.query_users().await.unwrap().pop().unwrap().role_name,
            "Engineer"
        );
        assert_eq!(repo.delete_user(changed.login_id).await.unwrap(), 1);
        assert_eq!(repo.query_users().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn authentication_uses_the_same_selected_fields_and_default_sql_collation() {
        let repo =
            MemoryRepository::new(vec![user(10000, "FixtureUser", "FixturePass", "Engineer")]);
        let authenticated = repo
            .authenticate("fixtureuser", "fixturepass")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(authenticated.login_id, 10000);
        assert_eq!(authenticated.role_name, "Engineer");
        assert!(
            repo.authenticate("fixtureuser", "wrong")
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn history_query_is_inclusive_by_time() {
        let repo = MemoryRepository::new(Vec::new());
        let day = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let start = day.and_hms_opt(3, 0, 0).unwrap();
        let end = day.and_hms_opt(4, 0, 0).unwrap();
        repo.insert_historical_fixture(start, sample()).await;
        repo.insert_historical_fixture(end, sample()).await;
        assert_eq!(repo.query_history(start, end).await.unwrap().len(), 2);
        assert_eq!(repo.query_history(end, end).await.unwrap().len(), 1);
    }
}
