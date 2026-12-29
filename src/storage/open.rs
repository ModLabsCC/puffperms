//! Picks the storage and the way of messages that `config.yml` asks for.

use std::path::Path;
use std::rc::Rc;

use serde_json::json;

use super::Backend;
use super::file::FileStore;
use super::mongo::MongoStore;
use super::puffcube::{OWNER, PuffcubeStore};
use super::sql::{Dialect, SqlStore};
use crate::core::config::{Config, Database};
use crate::messaging::Way;
use crate::net::Result;
use crate::puffcube::{Place, Puffcube};

/// Where each kind of data is saved. Most of the time that is the same place for all of them
#[derive(Clone)]
pub struct Storage {
    pub users: Rc<Backend>,
    pub groups: Rc<Backend>,
    pub tracks: Rc<Backend>,
    pub names: Rc<Backend>,
    pub log: Rc<Backend>,
}

impl Storage {
    pub fn single(backend: Backend) -> Self {
        let backend = Rc::new(backend);
        Self {
            users: backend.clone(),
            groups: backend.clone(),
            tracks: backend.clone(),
            names: backend.clone(),
            log: backend,
        }
    }

    fn parts(&self) -> [&Rc<Backend>; 5] {
        [
            &self.users,
            &self.groups,
            &self.tracks,
            &self.names,
            &self.log,
        ]
    }

    /// Every place once
    fn places(&self) -> Vec<&Rc<Backend>> {
        let mut out: Vec<&Rc<Backend>> = Vec::new();
        for part in self.parts() {
            if !out.iter().any(|other| Rc::ptr_eq(other, part)) {
                out.push(part);
            }
        }
        out
    }

    pub fn name(&self) -> String {
        let names: Vec<&str> = self.places().iter().map(|place| place.name()).collect();
        names.join(", ")
    }

    pub async fn ping(&self) -> Result<()> {
        for place in self.places() {
            place.ping().await?;
        }
        Ok(())
    }

    /// Whether somebody changed a file by hand
    pub fn changed_outside(&self) -> bool {
        let mut changed = false;
        // Every place has to look, so that it remembers what it saw
        for place in self.places() {
            if let Backend::File(store) = &**place {
                changed |= store.changed_outside();
            }
        }
        changed
    }
}

/// What is needed to find the right storage
pub struct Opener<'a> {
    pub config: &'a Config,
    pub folder: &'a Path,
    pub puffcube: &'a Puffcube,
    /// The place of this server in a network on Puffcube
    pub place: Option<&'a Place>,
}

/// The key in the data of the network that says which storage all of its servers use
const CHOICE: &str = "storage";

impl Opener<'_> {
    pub async fn storage(&self) -> Result<Storage> {
        let Some(split) = &self.config.split_storage else {
            return Ok(Storage::single(
                self.open(&self.config.storage_method).await?,
            ));
        };
        let mut open: Vec<(String, Rc<Backend>)> = Vec::new();
        let mut parts = Vec::new();
        for kind in ["user", "group", "track", "uuid", "log"] {
            let method = split
                .get(kind)
                .map_or(&self.config.storage_method, |method| method)
                .to_lowercase();
            let known = open.iter().find(|(other, _)| *other == method);
            let backend = if let Some((_, backend)) = known {
                backend.clone()
            } else {
                let backend = Rc::new(self.open(&method).await?);
                open.push((method, backend.clone()));
                backend
            };
            parts.push(backend);
        }
        let mut parts = parts.into_iter();
        let mut next = || parts.next().ok_or("a storage is missing");
        Ok(Storage {
            users: next()?,
            groups: next()?,
            tracks: next()?,
            names: next()?,
            log: next()?,
        })
    }

    async fn open(&self, method: &str) -> Result<Backend> {
        let database = &self.config.database;
        match method {
            "auto" => match self.place {
                Some(_) => self.of_network().await,
                None => self.files("yaml"),
            },
            "puffcube" if self.place.is_some() => {
                Ok(Backend::Puffcube(PuffcubeStore::new(self.puffcube.clone())))
            }
            "puffcube" => Err(
                "storage-method is puffcube, but this server is not in a network \
                               on Puffcube"
                    .to_owned(),
            ),
            "postgresql" | "postgres" => sql(Dialect::Postgres, "PostgreSQL", database).await,
            "mysql" => sql(Dialect::MySql, "MySQL", database).await,
            "mariadb" => sql(Dialect::MySql, "MariaDB", database).await,
            "mongodb" | "mongo" => {
                let store = MongoStore::new(database)?;
                store.prepare().await?;
                Ok(Backend::Mongo(store))
            }
            "h2" | "sqlite" => Err(format!(
                "storage-method is {method}, which does not exist for Puffkin. Use auto instead. To \
                 take your data with you, type /lp export on the old server and /lp import here"
            )),
            other => self.files(other),
        }
    }

    fn files(&self, method: &str) -> Result<Backend> {
        FileStore::new(method, self.folder)
            .map(Backend::File)
            .ok_or_else(|| format!("storage-method is {method}, which puffperms does not know"))
    }

    /// The first server of a network decides for all of them, so that they never use different
    /// places. After that, a database that is gone for a moment does not change it
    async fn of_network(&self) -> Result<Backend> {
        let database = Database {
            address: "127.0.0.1:5432".to_owned(),
            database: "puffcube".to_owned(),
            username: "puffcube".to_owned(),
            password: String::new(),
            ..self.config.database.clone()
        };
        let (mut choice, _) = self.puffcube.load(OWNER, CHOICE).await?;
        if choice.is_null() {
            let works = sql(Dialect::Postgres, "PostgreSQL", &database)
                .await
                .is_ok();
            let wanted = json!(if works { "postgresql" } else { "puffcube" });
            self.puffcube
                .change(OWNER, CHOICE, |old| old.is_null().then(|| wanted.clone()))
                .await?;
            choice = self.puffcube.load(OWNER, CHOICE).await?.0;
        }
        if choice == "postgresql" {
            sql(Dialect::Postgres, "PostgreSQL", &database).await
        } else {
            Ok(Backend::Puffcube(PuffcubeStore::new(self.puffcube.clone())))
        }
    }

    /// How servers tell each other about changes, or nothing
    pub fn messages(&self, storage: &Storage) -> Result<Option<Way>> {
        let sql = || match &*storage.users {
            Backend::Sql(store) => Some(Way::Sql(store.clone())),
            _ => None,
        };
        let service = self.config.messaging_service.as_str();
        match service {
            "auto" if self.place.is_some() => Ok(Some(Way::Puffcube(self.puffcube.clone()))),
            "auto" => Ok(sql()),
            "none" | "notify" | "" => Ok(None),
            "puffcube" if self.place.is_some() => Ok(Some(Way::Puffcube(self.puffcube.clone()))),
            "puffcube" => Err("this server is not in a network on Puffcube".to_owned()),
            "sql" | "mysql" | "mariadb" | "postgresql" => sql()
                .map(Some)
                .ok_or_else(|| "storage-method is not such a database".to_owned()),
            "redis" => Ok(Some(Way::Redis(self.config.redis.clone()))),
            "nats" => Ok(Some(Way::Nats(self.config.nats.clone()))),
            _ => Err("puffperms does not know it".to_owned()),
        }
        .map_err(|error| format!("messaging-service is {service}, but {error}"))
    }
}

async fn sql(dialect: Dialect, name: &str, database: &Database) -> Result<Backend> {
    let store = SqlStore::new(dialect, name, database)?;
    store.prepare().await?;
    Ok(Backend::Sql(Rc::new(store)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::run;
    use crate::testing::fake_puffcube;

    #[test]
    fn a_network_shares_its_data() {
        run(async {
            let puffcube = fake_puffcube().await;
            let place = Place {
                name: "bedwars-1".into(),
                group: "bedwars".into(),
            };
            let config = Config::default();
            let folder = std::env::temp_dir();
            let mut opener = Opener {
                config: &config,
                folder: &folder,
                puffcube: &puffcube,
                place: Some(&place),
            };
            // Another server already decided
            puffcube
                .change(OWNER, CHOICE, |_| Some(json!("puffcube")))
                .await
                .unwrap();
            let storage = opener.storage().await.unwrap();
            assert_eq!(storage.name(), "Puffcube");
            let way = opener.messages(&storage).unwrap();
            assert!(matches!(way, Some(Way::Puffcube(_))));

            // Outside of a network, files are the best that there is
            opener.place = None;
            let storage = opener.storage().await.unwrap();
            assert_eq!(storage.name(), "YAML");
            assert!(opener.messages(&storage).unwrap().is_none());
        });
    }

    #[test]
    fn parts_can_be_apart() {
        run(async {
            let parse = |yaml: &str| Config::parse(yaml).unwrap();
            let config = parse(
                "storage-method: json\nsplit-storage:\n  enabled: true\n  methods:\n    log: toml",
            );
            let folder = std::env::temp_dir();
            let puffcube = Puffcube::default();
            let opener = Opener {
                config: &config,
                folder: &folder,
                puffcube: &puffcube,
                place: None,
            };
            let storage = opener.storage().await.unwrap();
            assert_eq!(storage.name(), "JSON, TOML");
            assert!(Rc::ptr_eq(&storage.users, &storage.names));
            for method in ["h2", "nonsense", "puffcube"] {
                let config = parse(&format!("storage-method: {method}"));
                let opener = Opener {
                    config: &config,
                    ..opener
                };
                let error = opener.storage().await.err().unwrap();
                assert!(error.contains(method), "{error}");
            }
        });
    }
}
