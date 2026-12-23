---
license: MIT
name: async-patterns
description: >
  Supervise Rust tasks and broadcast subscriptions in Prometheus Fabric.
  Use for cancellation, application shutdown, queue bounds, lag recovery
  and shared state in a Tokio service. For synchronous code keep the
  existing execution model.
language: rust
metadata:
  version: '1.0.0'
  tags: "rust, patterns"
---

# Async patterns for Rust services

Follow `prometheus-rust-workspace` for command authority. Inspect existing
diagnostics at B0–B3. Run adopted checks at B4 and only authorized repairs at B5.

## Choose the owner

Prefer one owner and bounded messages for stateful I/O. A borrowed value is
enough for a scoped operation. Use `Arc` for genuinely shared ownership and
decide separately how to synchronize mutation.

- For a short, low-contention, synchronous critical section compare
  `std::sync::Mutex` and an existing `parking_lot::Mutex`. Preserve the
  project's panic/poisoning policy. Release blocking guards before an await.
- Use an async lock where waiting must yield or access must span I/O. Review
  lock order, cancellation and maximum hold time. Keep local stop independent
  of provider locks.
- Snapshot just the data needed for a long operation. Before acting, recheck
  job ID, current generation, target revision and authority at the final post
  boundary. A shorter lock scope alone cannot prevent stale work.

## Own the broadcast subscription

This example consumes **observations** only. Use the pinned Tokio runtime with
`rt`, `macros`, `sync` and `time`, and a compatible `tokio-util` with
`rt`. The application owns the worker handle. Dropping a Tokio `JoinHandle`
detaches the task. Keep the supervisor alive until the worker is joined.

```rust
use std::time::Duration;
use tokio::{sync::broadcast, task::{JoinError, JoinHandle}, time::timeout};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
enum End {
    Cancelled,
    Closed,
    Resync(u64),
}

type Worker = JoinHandle<End>;

fn subscribe(
    mut rx: broadcast::Receiver<u64>,
    stop: CancellationToken,
    observe: impl Fn(u64) + Send + 'static,
) -> Worker {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = stop.cancelled() => return End::Cancelled,
                item = rx.recv() => match item {
                    Ok(revision) => observe(revision),
                    Err(broadcast::error::RecvError::Closed) => return End::Closed,
                    Err(broadcast::error::RecvError::Lagged(n)) => return End::Resync(n),
                }
            }
        }
    })
}

#[derive(Debug)]
enum Shutdown {
    Joined(Result<End, JoinError>),
    Incomplete,
}

async fn shutdown(
    stop: &CancellationToken,
    worker: &mut Worker,
    grace: Duration,
) -> Shutdown {
    stop.cancel();
    match timeout(grace, &mut *worker).await {
        Ok(result) => Shutdown::Joined(result),
        Err(_) => {
            worker.abort();
            // The caller still owns the handle and must observe termination.
            Shutdown::Incomplete
        }
    }
}
```

Pass a fast, nonblocking observation callback. Register the handle before
admitting traffic. Monitor normal completion as well as stop. Use a single
owner to select between `&mut worker` and the shutdown request. Process a
ready result once and call `shutdown` only when the shutdown branch wins.
After `Incomplete`, retain and reap the handle in the supervisor and report
cleanup as unconfirmed until the join resolves. Distinguish cancellation from
panic. Never poll a completed handle twice. On `Resync`, invalidate cached
authority and re-read authoritative state before acting again.

## Select a shutdown source

A desktop window close, helper disconnect or service shutdown requests
cancellation from the same supervisor. Stop admission and revoke authority
before waiting for tasks. Keep the application runtime alive during cleanup.
For a command-line process with Tokio's `signal` feature use platform-specific
registration behind conditional compilation.

```rust
#[cfg(unix)]
async fn shutdown_signal() -> std::io::Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        event = term.recv() => event.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "signal stream ended")
        }),
    }
}

#[cfg(windows)]
async fn shutdown_signal() -> std::io::Result<()> {
    tokio::signal::ctrl_c().await
}
```

Use the host lifecycle callback for other targets. Propagate registration
errors through the same cleanup path. For Axum, pair graceful server shutdown
with explicit draining of supervised tasks.

## Timeouts and backpressure

Bound channel capacity and outstanding work. Specify whether overload waits,
rejects or coalesces requests. A command that changes state needs a durable
disposition before replay. A timeout after a post leaves the effect uncertain.
Require reconciliation. Retry only safe, idempotent requests within their budget.

Use a bounded blocking pool for blocking work. A started `spawn_blocking` task
can keep running after abort. Provide cooperative exit or process isolation,
account for unfinished tasks and never infer cleanup from a timer alone.
