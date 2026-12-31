//! Semantic search: local multilingual embeddings stored next to each
//! passage and compared by pgvector.
//!
//! Document content is split into passages ([`rechunk`], inside the write's
//! transaction). The [`worker`] embeds passages that have no embedding yet,
//! a batch at a time, and [`nearest`] embeds a query and ranks a bot's
//! documents by their closest passage.
//!
//! The model is `intfloat/multilingual-e5-small` (384 dimensions, Korean
//! and English among about 100 languages), served on the CPU by a Text
//! Embeddings Inference sidecar whose image holds the pinned model files
//! (`deploy/embeddings.Dockerfile`). The engine finds it at
//! `CROFFLE_EMBEDDING_URL`, which must name a local host: a loopback or
//! private address, or a dotless name such as the Compose service
//! `embeddings`. No credentials are ever sent. Without the variable, or
//! while the sidecar or pgvector is unavailable, passages wait in the queue
//! and [`nearest`] fails with [`Fault::Unavailable`]; keyword search is
//! unaffected.
//!
//! Content is never logged: failures carry only a [`Fault`].

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;
use std::time::Duration;

use crate::db::PgPool;
use crate::documents::dream_topic;
use sqlx::{Postgres, Transaction};
use url::{Host, Url};

use super::search::Limits;
use crate::outbound::MAX_BODY_BYTES;
use crate::{Fault, db};

/// Base URL of the embedding sidecar, for example `http://embeddings:8080`.
const URL_VAR: &str = "CROFFLE_EMBEDDING_URL";
/// Model and revision of every stored embedding. Rows of any other model
/// are embedded again; [`nearest`] compares only rows of this one.
const MODEL: &str = "intfloat/multilingual-e5-small@614241f622f53c4eeff9890bdc4f31cfecc418b3";
/// Length of the model's vectors; the SQL in [`nearest`] casts to
/// `vector(384)`.
const DIMENSIONS: usize = 384;
/// Prefixes the e5 models were trained with.
const QUERY: &str = "query: ";
const PASSAGE: &str = "passage: ";
/// Largest passage in bytes: about 300 to 500 tokens of English or Korean,
/// within the model's 512.
const CHUNK_BYTES: usize = 1200;
/// Passages per sidecar request: the batch the CPU server computes at once.
const BATCH: usize = 4;
/// Documents [`nearest`] returns at most, closest first.
const CANDIDATES: i64 = 100;
const PASSAGE_TIMEOUT: Duration = Duration::from_secs(60);
/// Pause while the queue is empty.
const IDLE: Duration = Duration::from_secs(1);
/// Backoff after a failure doubles from the first value up to the second,
/// which is also the pause while no sidecar is configured.
const RETRY: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(60));

static CLIENT: LazyLock<Result<reqwest::Client, Fault>> = LazyLock::new(crate::outbound::client);

#[cfg(test)]
tokio::task_local! {
    /// Base URL of the sidecar that a test uses instead of [`URL_VAR`]'s.
    pub(super) static TEST_SIDECAR: String;
}

fn sidecar() -> Result<String, Fault> {
    #[cfg(test)]
    if let Ok(url) = TEST_SIDECAR.try_with(Clone::clone) {
        return Ok(url);
    }
    std::env::var(URL_VAR).map_err(|_| Fault::Unavailable)
}

/// Replaces the passages of document `id` with those of `content`.
/// Unchanged passages (same position and text) keep their embedding; the
/// others are deleted with theirs, and new ones join the queue, so no stale
/// passage or embedding survives the transaction.
pub(super) async fn rechunk(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    content: &str,
) -> Result<(), Fault> {
    let passages = chunks(content);
    let positions: Vec<i32> = (0..).take(passages.len()).collect();
    sqlx::query(
        "DELETE FROM croffle.document_chunks AS c
         WHERE c.document_id = $1
           AND NOT EXISTS (
               SELECT FROM unnest($2::integer[], $3::text[]) AS n (position, content)
               WHERE n.position = c.position AND n.content = c.content
           )",
    )
    .bind(id)
    .bind(&positions)
    .bind(&passages)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO croffle.document_chunks (document_id, position, content)
         SELECT $1, n.position, n.content
         FROM unnest($2::integer[], $3::text[]) AS n (position, content)
         ON CONFLICT (workspace_id, document_id, position) DO NOTHING",
    )
    .bind(id)
    .bind(&positions)
    .bind(&passages)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Up to [`CANDIDATES`] documents of `bot`, no shared skill among them,
/// closest in meaning to `q`, each with its cosine similarity (higher is
/// closer) and its closest passage.
/// Only passages already embedded count. Fails with
/// [`Fault::Unavailable`] when no sidecar is configured or it fails, or
/// when pgvector is not enabled in the database.
pub async fn nearest(
    pool: &PgPool,
    bot: i64,
    q: &str,
    topics_only: bool,
    limits: Limits,
) -> Result<Vec<(i64, f64, String)>, Fault> {
    let query = embed(&[format!("{QUERY}{q}")], limits.embedding)
        .await
        .map_err(|fault| {
            tracing::warn!(fault = %fault, "semantic search unavailable");
            Fault::Unavailable
        })?
        .pop()
        .ok_or(Fault::Unavailable)?;
    let mut tx = match limits.statement {
        Some(limit) => db::bounded(pool, limit).await?,
        None => pool.begin().await?,
    };
    let rows = sqlx::query_as(concat!(
        "WITH scored AS (
             SELECT c.document_id, c.content, c.position,
                    c.embedding::vector(384) <=> $2::real[]::vector(384) AS distance
             FROM croffle.document_chunks AS c
             JOIN croffle.documents AS d ON d.id = c.document_id
             WHERE d.bot_id = $1 AND NOT d.shared AND d.skill_bot_ids IS NULL AND c.embedding_model = $3
               AND (NOT $5 OR (",
        dream_topic!(),
        "))
         ), best AS (
             SELECT DISTINCT ON (document_id) document_id, content, distance
             FROM scored
             ORDER BY document_id, distance, position
         )
         SELECT document_id, 1 - distance, content
         FROM best
         ORDER BY distance, document_id
         LIMIT $4",
    ))
    .bind(bot)
    .bind(query)
    .bind(MODEL)
    .bind(CANDIDATES)
    .bind(topics_only)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows)
}

/// Embeds queued passages until the process ends: a batch of up to
/// [`BATCH`] per sidecar request, backing off while the sidecar or the
/// database fails. Several engines may run it at once; a passage replaced
/// while its batch was out is simply not updated.
pub async fn worker(pool: PgPool) {
    let mut current = false;
    let mut retry = RETRY.0;
    loop {
        if std::env::var_os(URL_VAR).is_none_or(|url| url.is_empty()) {
            tokio::time::sleep(RETRY.1).await;
            continue;
        }
        match index_batch(&pool, &mut current).await {
            Ok(full) => {
                retry = RETRY.0;
                if !full {
                    tokio::time::sleep(IDLE).await;
                }
            }
            Err(fault) => {
                tracing::warn!(fault = %fault, "document indexing failed");
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(RETRY.1);
            }
        }
    }
}

/// Embeds one batch from the queue; true if the batch was full, so more
/// may be waiting. First returns embeddings of any other model to the
/// queue, once per process.
async fn index_batch(pool: &PgPool, current: &mut bool) -> Result<bool, Fault> {
    if !*current {
        sqlx::query(
            "UPDATE croffle.document_chunks SET embedding = NULL, embedding_model = NULL
             WHERE embedding_model <> $1",
        )
        .bind(MODEL)
        .execute(pool)
        .await?;
        *current = true;
    }
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.content FROM croffle.document_chunks c
         JOIN croffle.documents d ON d.id = c.document_id
         WHERE c.embedding IS NULL AND (d.bot_id IS NULL OR EXISTS (
             SELECT 1 FROM croffle.bots b WHERE b.id = d.bot_id))
         ORDER BY c.id LIMIT $1",
    )
    .bind(BATCH as i64)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(false);
    }
    let inputs: Vec<String> = rows
        .iter()
        .map(|(_, content)| format!("{PASSAGE}{content}"))
        .collect();
    let vectors = embed(&inputs, PASSAGE_TIMEOUT).await?;
    let mut tx = pool.begin().await?;
    for ((id, _), vector) in rows.iter().zip(vectors) {
        sqlx::query(
            "UPDATE croffle.document_chunks SET embedding = $2, embedding_model = $3
             WHERE id = $1 AND embedding IS NULL",
        )
        .bind(id)
        .bind(vector)
        .bind(MODEL)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(rows.len() == BATCH)
}

/// One sidecar request (`POST /embed` of Text Embeddings Inference):
/// normalized vectors for `inputs`, in order. Inputs longer than the model
/// allows are truncated by the sidecar.
async fn embed(inputs: &[String], timeout: Duration) -> Result<Vec<Vec<f32>>, Fault> {
    let url = endpoint(&sidecar()?)?;
    let client = CLIENT.as_ref().map_err(|fault| *fault)?;
    let mut response = client
        .post(url)
        .timeout(timeout)
        .json(&serde_json::json!({ "inputs": inputs, "normalize": true, "truncate": true }))
        .send()
        .await
        .map_err(|_| Fault::Unavailable)?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(Fault::Unavailable);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fault::Unavailable)? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(Fault::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    vectors(&body, inputs.len())
}

/// The `/embed` URL of the sidecar at base URL `value`: `http` or `https`
/// on a local host, without credentials, path, query, or fragment.
/// Anything else is [`Fault::Invalid`] and is never contacted.
fn endpoint(value: &str) -> Result<Url, Fault> {
    let mut url = Url::parse(value).map_err(|_| Fault::Invalid)?;
    let local = match url.host() {
        Some(Host::Domain(name)) => !name.contains('.'),
        Some(Host::Ipv4(ip)) => local_v4(ip),
        Some(Host::Ipv6(ip)) => ip.to_ipv4_mapped().map_or_else(|| local_v6(ip), local_v4),
        None => false,
    };
    if !local
        || !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Fault::Invalid);
    }
    url.set_path("/embed");
    Ok(url)
}

fn local_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private() || ip.is_link_local()
}

fn local_v6(ip: Ipv6Addr) -> bool {
    ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
}

/// Parses an `/embed` response: exactly `count` vectors of [`DIMENSIONS`]
/// finite values, none all zero (cosine distance needs a length).
fn vectors(body: &[u8], count: usize) -> Result<Vec<Vec<f32>>, Fault> {
    let vectors: Vec<Vec<f32>> = serde_json::from_slice(body).map_err(|_| Fault::Unavailable)?;
    let valid = vectors.len() == count
        && vectors.iter().all(|vector| {
            vector.len() == DIMENSIONS
                && vector.iter().all(|value| value.is_finite())
                && vector.iter().any(|value| *value != 0.0)
        });
    if valid {
        Ok(vectors)
    } else {
        Err(Fault::Unavailable)
    }
}

/// Splits `content` into trimmed passages of at most [`CHUNK_BYTES`],
/// each ending at the coarsest boundary available (see [`cut`]). Empty or
/// blank content has none.
fn chunks(content: &str) -> Vec<&str> {
    let mut passages = Vec::new();
    let mut rest = content.trim();
    while !rest.is_empty() {
        if rest.len() <= CHUNK_BYTES {
            passages.push(rest);
            break;
        }
        let (head, tail) = rest.split_at(cut(rest));
        passages.push(head.trim_end());
        rest = tail.trim_start();
    }
    passages
}

/// Where the next passage of `text` (longer than [`CHUNK_BYTES`] and not
/// starting with whitespace) ends: after the last paragraph break, line
/// break, sentence end, or space within the limit, taking the coarsest that
/// keeps at least a third of it, otherwise at the last character that fits.
fn cut(text: &str) -> usize {
    let mut end = CHUNK_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let window = &text[..end];
    ["\n\n", "\n", ". ", "? ", "! ", "。", " "]
        .iter()
        .filter_map(|separator| window.rfind(separator).map(|at| at + separator.len()))
        .find(|at| *at >= CHUNK_BYTES / 3)
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(content: &str) -> Vec<&str> {
        let passages = chunks(content);
        for passage in &passages {
            assert!(!passage.is_empty() && passage.len() <= CHUNK_BYTES);
            assert_eq!(passage.trim(), *passage);
        }
        let kept: String = passages.concat().split_whitespace().collect();
        let all: String = content.split_whitespace().collect();
        assert_eq!(kept, all, "passages lose or reorder text");
        passages
    }

    #[test]
    fn blank_content_has_no_passages() {
        assert!(chunks("").is_empty());
        assert!(chunks(" \n\t\n ").is_empty());
    }

    #[test]
    fn short_content_is_one_trimmed_passage() {
        assert_eq!(
            checked("\n  회의록: 배포 일정 확정  \n"),
            ["회의록: 배포 일정 확정"]
        );
    }

    #[test]
    fn paragraphs_end_passages() {
        let first = "First paragraph sentence. ".repeat(25);
        let second = "두 번째 문단입니다. ".repeat(20);
        let content = format!("{first}\n\n{second}");
        assert!(content.len() > CHUNK_BYTES);
        assert_eq!(checked(&content), [first.trim_end(), second.trim_end()]);
    }

    #[test]
    fn long_text_splits_between_words_and_characters() {
        let prose = "한국어와 English 문장이 섞인 긴 기록입니다. ".repeat(200);
        let passages = checked(&prose);
        assert!(passages.len() > 1);
        assert!(passages.iter().all(|passage| passage.ends_with('.')));

        // No boundary at all: cut at the last whole character that fits.
        let word = "가".repeat(1000);
        let passages = checked(&word);
        assert_eq!(passages.len(), 3);
        assert_eq!(passages[0].len(), CHUNK_BYTES);
    }

    #[test]
    fn largest_content_stays_bounded() {
        let content = "x".repeat(64 * 1024);
        assert_eq!(
            checked(&content).len(),
            (64 * 1024usize).div_ceil(CHUNK_BYTES)
        );
    }

    fn response(vectors: &[Vec<f32>]) -> Vec<u8> {
        serde_json::to_vec(vectors).unwrap_or_default()
    }

    #[test]
    fn vectors_need_count_dimensions_and_length() {
        let unit: Vec<f32> = (0..DIMENSIONS)
            .map(|i| if i == 0 { 1.0 } else { 0.0 })
            .collect();
        let parsed = vectors(&response(&[unit.clone(), unit.clone()]), 2);
        assert_eq!(parsed, Ok(vec![unit.clone(), unit.clone()]));

        assert_eq!(
            vectors(&response(std::slice::from_ref(&unit)), 2),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            vectors(&response(&[unit[1..].to_vec()]), 1),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            vectors(&response(&[vec![0.0; DIMENSIONS]]), 1),
            Err(Fault::Unavailable)
        );
        assert_eq!(
            vectors(b"{\"error\":\"overloaded\"}", 1),
            Err(Fault::Unavailable)
        );
        // Outside f32: parsed as infinity, which is refused.
        let huge = format!("[[1e39{}]]", ",0".repeat(DIMENSIONS - 1));
        assert_eq!(vectors(huge.as_bytes(), 1), Err(Fault::Unavailable));
    }

    #[test]
    fn endpoint_is_a_local_sidecar() {
        let embed = |value| endpoint(value).map(String::from);
        assert_eq!(
            embed("http://embeddings:8080"),
            Ok("http://embeddings:8080/embed".to_owned())
        );
        assert_eq!(
            embed("http://127.0.0.1:3000/"),
            Ok("http://127.0.0.1:3000/embed".to_owned())
        );
        assert!(embed("http://[fd00::5]:8080").is_ok());
        assert!(embed("http://10.1.2.3").is_ok());
        for refused in [
            "https://api.example.com",
            "http://8.8.8.8:8080",
            "http://[::ffff:8.8.8.8]",
            "http://user:secret@embeddings:8080",
            "http://embeddings:8080/v1",
            "http://embeddings:8080/?key=1",
            "ftp://embeddings",
            "embeddings:8080",
        ] {
            assert_eq!(embed(refused), Err(Fault::Invalid), "{refused}");
        }
    }
}
