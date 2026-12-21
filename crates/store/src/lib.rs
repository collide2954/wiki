//! Stores pages and revisions in PostgreSQL.
//!
//! Each save adds a revision (D4). A page is the latest revision with its
//! title. The table refuses updates and deletes.

mod title;

pub use title::{Title, TitleError};

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// An error of the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database refused or failed a query.
    #[error("database error")]
    Database(#[from] sqlx::Error),
    /// A migration failed.
    #[error("migration error")]
    Migration(#[from] sqlx::migrate::MigrateError),
}

/// The latest revision of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub title: Title,
    pub body: String,
    pub revision: i64,
    /// The day of the save, as `YYYY-MM-DD` in UTC.
    pub saved: String,
}

/// A pool of connections to the database.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    /// Connects to the database at `url`.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be reached.
    pub async fn connect(url: &str) -> Result<Self, StoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    /// Uses a pool that exists.
    #[must_use]
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Applies the migrations that the database does not have yet.
    ///
    /// # Errors
    ///
    /// Fails when a migration fails.
    pub async fn migrate(&self) -> Result<(), StoreError> {
        sqlx::migrate!("./migrations").run(&self.pool).await?;
        Ok(())
    }

    /// Saves `body` as a new revision of the page `title`, and returns the
    /// number of the revision.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn save(&self, title: &Title, body: &str) -> Result<i64, StoreError> {
        let id: i64 =
            sqlx::query_scalar("insert into revisions (title, body) values ($1, $2) returning id")
                .bind(title.as_str())
                .bind(body)
                .fetch_one(&self.pool)
                .await?;
        Ok(id)
    }

    /// Loads the latest revision of the page `title`, or `None` when the page
    /// does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn load(&self, title: &Title) -> Result<Option<Page>, StoreError> {
        let row: Option<(i64, String, String)> = sqlx::query_as(
            "select id, body, to_char(saved_at at time zone 'UTC', 'YYYY-MM-DD') \
             from revisions where title = $1 order by id desc limit 1",
        )
        .bind(title.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(revision, body, saved)| Page {
            title: title.clone(),
            body,
            revision,
            saved,
        }))
    }

    /// Returns the link targets that name no saved page, in their order. A
    /// target that is not a valid title names no page.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn missing(&self, targets: &[String]) -> Result<Vec<String>, StoreError> {
        let titles: Vec<Option<Title>> = targets.iter().map(|t| Title::parse(t).ok()).collect();
        let names: Vec<String> = titles
            .iter()
            .flatten()
            .map(|t| t.as_str().to_owned())
            .collect();
        let found: Vec<String> = if names.is_empty() {
            Vec::new()
        } else {
            sqlx::query_scalar("select distinct title from revisions where title = any($1)")
                .bind(&names)
                .fetch_all(&self.pool)
                .await?
        };
        Ok(targets
            .iter()
            .zip(&titles)
            .filter(|(_, title)| {
                !title
                    .as_ref()
                    .is_some_and(|t| found.iter().any(|f| f == t.as_str()))
            })
            .map(|(target, _)| target.clone())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{Store, Title};
    use sqlx::PgPool;

    fn title(s: &str) -> Title {
        Title::parse(s).unwrap_or_else(|e| unreachable!("{e}"))
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_saved_page_loads(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        let t = title("Serotonin transporter");
        let id = store.save(&t, "First.").await?;
        let page = store.load(&t).await?;
        let today: String =
            sqlx::query_scalar("select to_char(now() at time zone 'UTC', 'YYYY-MM-DD')")
                .fetch_one(&store.pool)
                .await?;
        assert_eq!(
            page.map(|p| (p.body, p.revision, p.saved)),
            Some(("First.".to_owned(), id, today))
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_latest_revision_wins(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        let t = title("Page");
        store.save(&t, "One.").await?;
        let second = store.save(&t, "Two.").await?;
        let page = store.load(&t).await?;
        assert_eq!(
            page.map(|p| (p.body, p.revision)),
            Some(("Two.".to_owned(), second))
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn missing_targets_are_those_with_no_page(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        store.save(&title("Here"), "x").await?;
        let targets = ["Here", "Not here", "Bad/title"].map(str::to_owned);
        assert_eq!(store.missing(&targets).await?, ["Not here", "Bad/title"]);
        assert_eq!(
            store.missing(&["Bad/title".to_owned()]).await?,
            ["Bad/title"]
        );
        assert_eq!(store.missing(&[]).await?, Vec::<String>::new());
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_missing_page_is_none(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        assert_eq!(store.load(&title("Nothing here")).await?, None);
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn revisions_cannot_change(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool.clone());
        store.save(&title("Page"), "One.").await?;
        for statement in [
            "update revisions set body = 'x'",
            "delete from revisions",
            "truncate revisions",
        ] {
            let result = sqlx::query(statement).execute(&pool).await;
            assert!(result.is_err(), "{statement} was allowed");
        }
        Ok(())
    }

    #[sqlx::test(migrations = false)]
    async fn migrate_creates_the_table(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        store.migrate().await?;
        store.migrate().await?;
        assert_eq!(store.load(&title("Page")).await?, None);
        Ok(())
    }

    #[tokio::test]
    async fn connect_fails_with_no_database() {
        let result = Store::connect("postgres://nobody@127.0.0.1:1/none").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn connect_works() -> Result<(), super::StoreError> {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        let store = Store::connect(&url).await?;
        store.migrate().await?;
        Ok(())
    }
}
