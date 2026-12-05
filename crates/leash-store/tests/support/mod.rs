//! A database of its own for each test, on the server scripts/test-postgres started.

use std::sync::atomic::{AtomicU32, Ordering};

use postgres::{Client, NoTls};

static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct Database {
    server: String,
    name: String,
}

impl Database {
    pub fn new() -> Self {
        let server = std::env::var("LEASH_TEST_DATABASE_URL")
            .expect("LEASH_TEST_DATABASE_URL is not set: eval \"$(scripts/test-postgres start)\"");
        let name = format!(
            "leash_test_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let mut admin = Client::connect(&server, NoTls).unwrap();
        admin
            .batch_execute(&format!("create database {name}"))
            .unwrap();
        Self { server, name }
    }

    pub fn url(&self) -> String {
        // The last dbname wins.
        format!("{} dbname={}", self.server, self.name)
    }

    /// A connection that goes round the store.
    pub fn client(&self) -> Client {
        Client::connect(&self.url(), NoTls).unwrap()
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        if let Ok(mut admin) = Client::connect(&self.server, NoTls) {
            let _ = admin.batch_execute(&format!(
                "drop database if exists {} with (force)",
                self.name
            ));
        }
    }
}
