//! Database manager.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use serenity::all::GuildId;
use sqlx::SqlitePool;
use tokio::sync::OnceCell;

use crate::db::guild_db;

/// A guild's pool, which is set once its database has been opened.
type PoolCell = Arc<OnceCell<SqlitePool>>;

/// Opens and keeps track of every guild's database.
///
/// Guilds don't wait on each other, so a slow or broken database only affects
/// its own guild.
#[derive(Debug)]
pub struct DbManager {
    directory: PathBuf,
    pools: Mutex<HashMap<GuildId, PoolCell>>,
}
impl DbManager {
    /// Create a new `DbManager`. Nothing is opened or created yet.
    ///
    /// # Arguments
    ///
    /// - `data_directory` (`&Path`) - The data directory. Databases go in `guilds/` inside of it.
    ///
    /// # Returns
    ///
    /// - `Self` - The manager.
    pub fn new(data_directory: &Path) -> Self {
        Self {
            directory: data_directory.join("guilds"),
            pools: Mutex::default(),
        }
    }

    /// Get a guild's database, opening or creating it if needed.
    ///
    /// If opening fails, the next call tries again.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    ///
    /// # Returns
    ///
    /// - `sqlx::Result<SqlitePool>` - The guild's database.
    ///
    /// # Errors
    ///
    /// * If the directory cannot be created.
    /// * If the database cannot be opened or migrated.
    pub async fn get(&self, guild: GuildId) -> sqlx::Result<SqlitePool> {
        // only hold the lock to find the cell, not while opening
        let cell = Arc::clone(self.lock_pools().entry(guild).or_default());
        cell.get_or_try_init(|| async {
            tokio::fs::create_dir_all(&self.directory).await?;
            guild_db::open(&self.directory.join(format!("{guild}.db"))).await
        })
        .await
        .cloned()
    }

    /// Close a guild's database if it's open. Its file is kept.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    pub async fn close(&self, guild: GuildId) {
        let cell = self.lock_pools().remove(&guild);
        if let Some(pool) = cell.as_ref().and_then(|cell| cell.get()) {
            pool.close().await;
        }
    }

    /// Close every open database, waiting for running queries to finish.
    pub async fn close_all(&self) {
        let cells = std::mem::take(&mut *self.lock_pools());
        for pool in cells.values().filter_map(|cell| cell.get()) {
            pool.close().await;
        }
    }

    /// Lock the map of pools.
    fn lock_pools(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<GuildId, PoolCell>> {
        // the map is never left half-changed, so it's fine after a panic
        self.pools.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    const A: GuildId = GuildId::new(123456789012345678);
    const B: GuildId = GuildId::new(234567890123456789);

    async fn mark(pool: &SqlitePool, channel: i64) {
        sqlx::query("INSERT INTO channel_sync_state VALUES (?, NULL, 0)")
            .bind(channel)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn marks(pool: &SqlitePool) -> Vec<i64> {
        sqlx::query_scalar("SELECT channel_id FROM channel_sync_state")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn guilds_have_separate_files() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("new").join("data");
        let manager = DbManager::new(&data);
        assert!(!data.exists());

        mark(&manager.get(A).await.unwrap(), 1).await;
        mark(&manager.get(B).await.unwrap(), 2).await;
        assert_eq!(marks(&manager.get(A).await.unwrap()).await, [1]);
        assert_eq!(marks(&manager.get(B).await.unwrap()).await, [2]);
        for guild in [A, B] {
            assert!(data.join(format!("guilds/{guild}.db")).is_file());
        }
        manager.close_all().await;
    }

    #[tokio::test]
    async fn simultaneous_requests_share_a_pool() {
        let dir = tempdir().unwrap();
        let manager = DbManager::new(dir.path());
        let (first, second) = tokio::join!(manager.get(A), manager.get(A));

        // closing one closes the other only if they're the same pool
        first.unwrap().close().await;
        assert!(second.unwrap().is_closed());
    }

    #[tokio::test]
    async fn closing_keeps_data() {
        let dir = tempdir().unwrap();
        let manager = DbManager::new(dir.path());
        let pool = manager.get(A).await.unwrap();
        mark(&pool, 1).await;

        manager.close(A).await;
        assert!(pool.is_closed());
        manager.close(B).await; // never opened

        assert_eq!(marks(&manager.get(A).await.unwrap()).await, [1]);
        manager.close_all().await;
    }

    #[tokio::test]
    async fn broken_database_only_affects_its_guild() {
        let dir = tempdir().unwrap();
        let manager = DbManager::new(dir.path());
        let broken = dir.path().join(format!("guilds/{A}.db"));
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::write(&broken, "not a database ".repeat(100)).unwrap();

        assert!(manager.get(A).await.is_err());
        assert!(manager.get(B).await.is_ok());

        // works again once fixed, without a restart
        std::fs::remove_file(&broken).unwrap();
        assert!(manager.get(A).await.is_ok());
        manager.close_all().await;
    }
}
