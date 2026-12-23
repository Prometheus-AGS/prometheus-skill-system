# rust-async-patterns — detailed patterns and worked examples

Use these fragments with the project's existing types and dependencies. Follow
the command and evidence rules in the [parent skill](../SKILL.md).

### Pattern 1: Bounded concurrent reads

Keep futures scoped to the caller when a separate runtime task is unnecessary.
This example consumes a finite batch. Preserve each input identity and error
even though results can arrive in any order. For an infinite stream, drain
incrementally instead of collecting.

```rust
use futures::stream::{self, StreamExt};
use std::num::NonZeroUsize;

async fn fetch_batch(
    urls: Vec<String>,
    limit: NonZeroUsize,
) -> Vec<(String, anyhow::Result<String>)> {
    stream::iter(urls)
        .map(|url| async move {
            let result = fetch_data(&url).await;
            (url, result)
        })
        .buffer_unordered(limit.get())
        .collect()
        .await
}
```

### Pattern 2: Channel ownership

A bounded producer must run concurrently with its consumer. Move or drop all
senders so the receiver can observe closure. This finite example keeps both
futures under the same owner.

```rust
async fn deliver(values: Vec<u64>) -> Result<Vec<u64>, tokio::sync::mpsc::error::SendError<u64>> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let producer = async move {
        for item in values {
            tx.send(item).await?;
        }
        Ok::<(), tokio::sync::mpsc::error::SendError<u64>>(())
    };
    let consumer = async move {
        let mut seen = Vec::new();
        while let Some(value) = rx.recv().await {
            seen.push(value);
        }
        seen
    };
    let (sent, seen) = tokio::join!(producer, consumer);
    sent?;
    Ok(seen)
}
```

Use oneshot for a single reply and watch for latest-value updates. On broadcast
lag, resynchronize from a trusted revision before any further effect. On closure
stop the subscription. Never spin on a terminal receive error.

### Pattern 3: Async Error Handling

```rust
use anyhow::{Context, Result};
use std::time::Duration;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ServiceError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Timeout after {0:?}")]
    Timeout(std::time::Duration),
}

// Using anyhow for application errors
async fn process_request(id: &str) -> Result<Response> {
    let data = fetch_data(id)
        .await
        .context("Failed to fetch data")?;

    let parsed = parse_response(&data)
        .context("Failed to parse response")?;

    Ok(parsed)
}

// Using custom errors for library code
async fn get_user(id: &str) -> Result<User, ServiceError> {
    let result = db.query(id).await?;

    match result {
        Some(user) => Ok(user),
        None => Err(ServiceError::NotFound(id.to_string())),
    }
}

// Timeout wrapper
use tokio::time::timeout;

async fn with_timeout<T, F>(duration: Duration, future: F) -> Result<T, ServiceError>
where
    F: std::future::Future<Output = Result<T, ServiceError>>,
{
    timeout(duration, future)
        .await
        .map_err(|_| ServiceError::Timeout(duration))?
}
```

### Pattern 4: Graceful shutdown

Keep the listener in an application-owned supervisor. A desktop close, CLI
shutdown or stop request should revoke admission and cancel the worker through
the same path. A dropped handle detaches the task. Waiting a fixed time cannot
confirm cleanup.

```rust
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;

fn start_observer(
    stop: CancellationToken,
    mut rx: tokio::sync::watch::Receiver<u64>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = stop.cancelled() => break,
                changed = rx.changed() => {
                    if changed.is_err() { break; }
                    let revision = *rx.borrow_and_update();
                    tracing::debug!(revision, "observed revision");
                }
            }
        }
    })
}

async fn stop_observer(
    stop: &CancellationToken,
    task: &mut JoinHandle<()>,
    grace: std::time::Duration,
) -> Result<Result<(), JoinError>, tokio::time::error::Elapsed> {
    stop.cancel();
    tokio::time::timeout(grace, &mut *task).await
}
```

An elapsed deadline leaves the handle with its owner. Report incomplete
cleanup, revoke any remaining authority, request abort if safe and retain
the handle for reaping. On a completed join distinguish worker panic from
normal exit. Never poll a completed task again. Use an application callback
for desktop close, a supported signal API for command-line tools and
`#[cfg(unix)]` around Unix-only signal registration.

### Pattern 5: Async Traits

```rust
use async_trait::async_trait;

#[async_trait]
pub trait Repository {
    async fn get(&self, id: &str) -> Result<Entity>;
    async fn save(&self, entity: &Entity) -> Result<()>;
    async fn delete(&self, id: &str) -> Result<()>;
}

pub struct PostgresRepository {
    pool: sqlx::PgPool,
}

#[async_trait]
impl Repository for PostgresRepository {
    async fn get(&self, id: &str) -> Result<Entity> {
        sqlx::query_as!(Entity, "SELECT * FROM entities WHERE id = $1", id)
            .fetch_one(&self.pool)
            .await
            .map_err(Into::into)
    }

    async fn save(&self, entity: &Entity) -> Result<()> {
        sqlx::query!(
            "INSERT INTO entities (id, data) VALUES ($1, $2)
             ON CONFLICT (id) DO UPDATE SET data = $2",
            entity.id,
            entity.data
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete(&self, id: &str) -> Result<()> {
        sqlx::query!("DELETE FROM entities WHERE id = $1", id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

// Trait object usage
async fn process(repo: &dyn Repository, id: &str) -> Result<()> {
    let entity = repo.get(id).await?;
    // Process...
    repo.save(&entity).await
}
```

### Pattern 6: Streams and Async Iteration

```rust
use futures::stream::{self, Stream, StreamExt};
use async_stream::stream;

// Create stream from async iterator
fn numbers_stream() -> impl Stream<Item = i32> {
    stream! {
        for i in 0..10 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            yield i;
        }
    }
}

// Process stream
async fn process_stream() {
    let stream = numbers_stream();

    // Map and filter
    let processed: Vec<_> = stream
        .filter(|n| futures::future::ready(*n % 2 == 0))
        .map(|n| n * 2)
        .collect()
        .await;

    println!("{:?}", processed);
}

// Chunked processing
async fn process_in_chunks() {
    let stream = numbers_stream();

    let chunks = stream.chunks(3);
    futures::pin_mut!(chunks);

    while let Some(chunk) = chunks.next().await {
        println!("Processing chunk: {:?}", chunk);
    }
}

// Merge multiple streams
async fn merge_streams() {
    let stream1 = numbers_stream();
    let stream2 = numbers_stream();

    let merged = stream::select(stream1, stream2);

    merged
        .for_each(|n| async move {
            println!("Got: {}", n);
        })
        .await;
}
```

### Pattern 7: Resource management

Use the project's resource pool and keep its lease with the consuming task.
A custom pool must return or retire a connection before advertising its
permit again. Avoid spawning asynchronous work from `Drop`. Use an explicit
async close with a deadline and a synchronous fallback that withdraws the
resource. Record unfinished cleanup after a failed join or timeout. Timeouts
after an external post require reconciliation before any repeat action.

For diagnostics, attach redacted task IDs and state transitions to the
existing tracing system. Keep privileged arguments, credentials and payloads
out of spans. New runtime probes require explicit packet scope.
