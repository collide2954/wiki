//! Stores pages and revisions in PostgreSQL.
//!
//! Each save adds a revision (D4). A page is the latest revision with its
//! title. The table refuses updates and deletes. It is partitioned by wiki
//! and by year (D385), and it keeps each text as a zstd frame (D386).

pub mod id;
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
    /// A stored text could not be read back.
    #[error("stored text: {0}")]
    Text(String),
}

/// The wiki of this installation. More wikis come with the settings of
/// D72; until then each row has wiki 1.
const WIKI: i64 = 1;

/// The zstd level for new texts. Level 3 is the default of zstd.
const LEVEL: i32 = 3;

fn compress(text: &str) -> Result<Vec<u8>, StoreError> {
    zstd::bulk::compress(text.as_bytes(), LEVEL).map_err(|e| StoreError::Text(e.to_string()))
}

fn decompress(frame: &[u8], dictionary: i32, size: i32) -> Result<String, StoreError> {
    if dictionary != 0 {
        return Err(StoreError::Text(format!("no dictionary {dictionary}")));
    }
    let size = usize::try_from(size).map_err(|e| StoreError::Text(e.to_string()))?;
    let bytes = zstd::bulk::decompress(frame, size).map_err(|e| StoreError::Text(e.to_string()))?;
    String::from_utf8(bytes).map_err(|e| StoreError::Text(e.to_string()))
}

/// A revision in the history of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    /// The public identifier (D387).
    pub id: String,
    /// The time of the save, as `YYYY-MM-DD HH:MM` in UTC.
    pub saved: String,
    /// The time of the save, in seconds since 1970.
    pub time: i64,
    /// The length of the text in bytes.
    pub size: i32,
    /// The summary of the save.
    pub summary: String,
}

/// A revision of a page with its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub title: Title,
    pub body: String,
    /// The public identifier of the revision (D387).
    pub revision: String,
    /// The day of the save, as `YYYY-MM-DD` in UTC.
    pub saved: String,
}

type PageRow = (String, Vec<u8>, i32, i32, String);

fn page_of(title: &Title, row: PageRow) -> Result<Page, StoreError> {
    let (public, body, dictionary, size, saved) = row;
    Ok(Page {
        title: title.clone(),
        body: decompress(&body, dictionary, size)?,
        revision: id::encode(&public).ok_or_else(|| StoreError::Text(public.clone()))?,
        saved,
    })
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

    /// Saves a new revision of the page `title` with a summary, and
    /// returns its public identifier. `links` are the targets of the wiki
    /// links in the text. They replace the links of the page (D24). A
    /// target that is not a valid title is left out.
    ///
    /// # Errors
    ///
    /// Fails when the database fails or the text cannot be compressed.
    pub async fn save(
        &self,
        title: &Title,
        body: &str,
        summary: &str,
        links: &[String],
    ) -> Result<String, StoreError> {
        let size = i32::try_from(body.len()).map_err(|e| StoreError::Text(e.to_string()))?;
        let mut targets: Vec<String> = links
            .iter()
            .filter_map(|l| Title::parse(l).ok())
            .map(|t| t.as_str().to_owned())
            .collect();
        targets.sort_unstable();
        targets.dedup();
        let mut tx = self.pool.begin().await?;
        let public: String = sqlx::query_scalar(
            "insert into revisions (wiki, title, body, size, summary) \
             values ($1, $2, $3, $4, $5) returning public_id::text",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .bind(compress(body)?)
        .bind(size)
        .bind(summary.trim())
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("delete from links where wiki = $1 and source = $2")
            .bind(WIKI)
            .bind(title.as_str())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "insert into links (wiki, source, target) \
             select $1, $2, unnest($3::text[])",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .bind(&targets)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        id::encode(&public).ok_or(StoreError::Text(public))
    }

    /// Adds one Loro update to the record of the live session of a page
    /// (D389).
    ///
    /// # Errors
    ///
    /// Gives an error if the database fails.
    pub async fn append_session_update(
        &self,
        title: &Title,
        update: &[u8],
    ) -> Result<(), StoreError> {
        sqlx::query("insert into session_updates (wiki, title, body) values ($1, $2, $3)")
            .bind(WIKI)
            .bind(title.as_str())
            .bind(update)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The Loro updates of the live session of a page, in the order of
    /// their writes. None for a page that has had no session.
    ///
    /// # Errors
    ///
    /// Gives an error if the database fails.
    pub async fn session_updates(&self, title: &Title) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(sqlx::query_scalar(
            "select body from session_updates where wiki = $1 and title = $2 order by seq",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .fetch_all(&self.pool)
        .await?)
    }

    /// The title and text of the latest revision of each page, in order of
    /// title, to fill the search index at startup.
    ///
    /// # Errors
    ///
    /// Fails when the database fails or a text cannot be read.
    pub async fn latest_pages(&self) -> Result<Vec<(String, String)>, StoreError> {
        let rows: Vec<(String, Vec<u8>, i32, i32)> = sqlx::query_as(
            "select distinct on (title) title, body, dictionary, size from revisions \
             where wiki = $1 order by title, id desc",
        )
        .bind(WIKI)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(title, body, dictionary, size)| {
                Ok((title, decompress(&body, dictionary, size)?))
            })
            .collect()
    }

    /// The titles of the pages that link to `title`, in order of title.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn links_to(&self, title: &Title) -> Result<Vec<String>, StoreError> {
        Ok(sqlx::query_scalar(
            "select source from links where wiki = $1 and target = $2 order by source",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Loads the latest revision of the page `title`, or `None` when the page
    /// does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn load(&self, title: &Title) -> Result<Option<Page>, StoreError> {
        let row: Option<PageRow> = sqlx::query_as(
            "select public_id::text, body, dictionary, size, \
             to_char(saved_at at time zone 'UTC', 'YYYY-MM-DD') \
             from revisions where wiki = $1 and title = $2 order by id desc limit 1",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| page_of(title, r)).transpose()
    }

    /// Loads the revision `id` of the page `title`, or `None` when the page
    /// has no such revision.
    ///
    /// # Errors
    ///
    /// Fails when the database fails or the text cannot be read.
    pub async fn revision(&self, title: &Title, id: &str) -> Result<Option<Page>, StoreError> {
        let Some(uuid) = id::decode(id) else {
            return Ok(None);
        };
        let row: Option<PageRow> = sqlx::query_as(
            "select public_id::text, body, dictionary, size, \
             to_char(saved_at at time zone 'UTC', 'YYYY-MM-DD') \
             from revisions where wiki = $1 and title = $2 and public_id = $3::uuid",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .bind(uuid)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|r| page_of(title, r)).transpose()
    }

    /// The revisions of the page `title`, the newest first.
    ///
    /// # Errors
    ///
    /// Fails when the database fails.
    pub async fn history(&self, title: &Title) -> Result<Vec<Revision>, StoreError> {
        let rows: Vec<(String, String, i64, i32, String)> = sqlx::query_as(
            "select public_id::text, \
             to_char(saved_at at time zone 'UTC', 'YYYY-MM-DD HH24:MI'), \
             extract(epoch from saved_at)::bigint, size, summary \
             from revisions where wiki = $1 and title = $2 order by id desc",
        )
        .bind(WIKI)
        .bind(title.as_str())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(public, saved, time, size, summary)| {
                Ok(Revision {
                    id: id::encode(&public).ok_or(StoreError::Text(public))?,
                    saved,
                    time,
                    size,
                    summary,
                })
            })
            .collect()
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
            sqlx::query_scalar(
                "select distinct title from revisions where wiki = $1 and title = any($2)",
            )
            .bind(WIKI)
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
        let id = store.save(&t, "First.", "", &[]).await?;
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
        store.save(&t, "One.", "", &[]).await?;
        let second = store.save(&t, "Two.", "", &[]).await?;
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
        store.save(&title("Here"), "x", "", &[]).await?;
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
    async fn the_history_lists_each_revision(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        let t = title("Page");
        let first = store.save(&t, "One.", "  First text  ", &[]).await?;
        let second = store.save(&t, "One. Two!", "", &[]).await?;
        store.save(&title("Other"), "x", "", &[]).await?;
        let history = store.history(&t).await?;
        let rows: Vec<(&str, i32, &str)> = history
            .iter()
            .map(|r| (r.id.as_str(), r.size, r.summary.as_str()))
            .collect();
        assert_eq!(
            rows,
            [(second.as_str(), 9, ""), (first.as_str(), 4, "First text")]
        );
        assert_eq!(history[0].saved.len(), 16);
        assert!(history[0].time >= history[1].time && history[1].time > 1_700_000_000);
        let old = store.revision(&t, &first).await?;
        assert_eq!(
            old.map(|p| (p.body, p.revision)),
            Some(("One.".to_owned(), first.clone()))
        );
        assert_eq!(store.revision(&title("Other"), &first).await?, None);
        assert_eq!(store.revision(&t, "not an id").await?, None);
        assert_eq!(store.history(&title("None")).await?, []);
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_text_is_stored_compressed(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool.clone());
        let text = "The same sentence again. ".repeat(400);
        store.save(&title("Long"), &text, "", &[]).await?;
        let stored: i32 = sqlx::query_scalar("select length(body) from revisions")
            .fetch_one(&pool)
            .await?;
        assert!(stored < 200, "{stored} bytes");
        assert_eq!(
            store.load(&title("Long")).await?.map(|p| p.body),
            Some(text)
        );
        Ok(())
    }

    #[test]
    fn a_bad_frame_is_an_error() {
        assert!(super::decompress(b"not zstd", 0, 8).is_err());
        assert!(super::decompress(&[], 7, 0).is_err());
        let frame = super::compress("\u{fffd}").unwrap_or_default();
        assert!(super::decompress(&frame, 0, 1).is_err());
        let bytes = zstd::bulk::compress(&[0xff, 0xfe], 3).unwrap_or_default();
        assert!(super::decompress(&bytes, 0, 2).is_err());
        assert!(super::decompress(&[], 0, -1).is_err());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_missing_page_is_none(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        assert_eq!(store.load(&title("Nothing here")).await?, None);
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn revisions_are_partitioned_by_wiki_and_time(
        pool: PgPool,
    ) -> Result<(), super::StoreError> {
        let keys: Vec<(String, String)> = sqlx::query_as(
            "select c.relname::text, pg_get_partkeydef(c.oid) from pg_class c \
             where c.relkind = 'p' and c.relname like 'revisions%' order by c.relname",
        )
        .fetch_all(&pool)
        .await?;
        assert_eq!(
            keys,
            [
                ("revisions".to_owned(), "LIST (wiki)".to_owned()),
                ("revisions_wiki_1".to_owned(), "RANGE (saved_at)".to_owned()),
            ]
        );
        let store = Store::from_pool(pool.clone());
        store.save(&title("Page"), "text", "", &[]).await?;
        let (table,): (String,) = sqlx::query_as("select tableoid::regclass::text from revisions")
            .fetch_one(&pool)
            .await?;
        assert!(table.starts_with("revisions_wiki_1_20"), "{table}");
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_latest_text_of_each_page_loads(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        store.save(&title("B"), "old", "", &[]).await?;
        store.save(&title("A"), "only", "", &[]).await?;
        store.save(&title("B"), "new", "", &[]).await?;
        assert_eq!(
            store.latest_pages().await?,
            [
                ("A".to_owned(), "only".to_owned()),
                ("B".to_owned(), "new".to_owned())
            ]
        );
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_save_replaces_the_links_of_its_page(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool);
        let links = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        store
            .save(
                &title("A"),
                "",
                "",
                &links(&["Target", " Target ", "", "Other"]),
            )
            .await?;
        store.save(&title("B"), "", "", &links(&["Target"])).await?;
        assert_eq!(store.links_to(&title("Target")).await?, ["A", "B"]);
        assert_eq!(store.links_to(&title("Other")).await?, ["A"]);
        store.save(&title("A"), "", "", &links(&["Other"])).await?;
        assert_eq!(store.links_to(&title("Target")).await?, ["B"]);
        assert_eq!(store.links_to(&title("Other")).await?, ["A"]);
        assert_eq!(store.links_to(&title("None")).await?, Vec::<String>::new());
        Ok(())
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn revisions_cannot_change(pool: PgPool) -> Result<(), super::StoreError> {
        let store = Store::from_pool(pool.clone());
        store.save(&title("Page"), "One.", "", &[]).await?;
        for statement in [
            "update revisions set summary = 'x'",
            "delete from revisions",
            "truncate revisions",
            "update revisions_wiki_1_2026 set summary = 'x'",
            "delete from revisions_wiki_1_2026",
            "truncate revisions_wiki_1",
            "truncate revisions_wiki_1_2027",
            "truncate revisions_other_wikis",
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

    #[sqlx::test(migrations = "./migrations")]
    async fn session_updates_load_in_their_order(
        pool: PgPool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let store = Store::from_pool(pool);
        let page = Title::parse("Live")?;
        let other = Title::parse("Other")?;
        assert_eq!(store.session_updates(&page).await?, Vec::<Vec<u8>>::new());
        store.append_session_update(&page, b"one").await?;
        store.append_session_update(&other, b"else").await?;
        store.append_session_update(&page, b"two").await?;
        assert_eq!(
            store.session_updates(&page).await?,
            vec![b"one".to_vec(), b"two".to_vec()]
        );
        Ok(())
    }
}
