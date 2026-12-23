---
name: rust-async-patterns
description: Master Rust async programming with Tokio, async traits, error handling, and concurrent patterns. Use when building async Rust applications, implementing concurrent systems, or debugging async code.
license: MIT
metadata:
  version: "1.0.0"
  tags: "rust, async, tokio, concurrency"
  upstream: "https://github.com/wshobson/agents/blob/main/plugins/systems-programming/skills/rust-async-patterns/SKILL.md"
  upstream-license: "MIT"
---

## Prometheus execution policy

Follow `prometheus-rust-workspace` and project pins. During B0–B3 use static reading and existing editor diagnostics only. Finish all phase production work before authoring BDD steps. Execute the adopted packet once at B4 and only the authorized affected entries and controls at B5. Commands in examples are candidates for that packet. Only behavior observed through the production entry point with real collaborators can qualify the result.

# Rust Async Patterns

Production patterns for async Rust programming with Tokio runtime, including tasks, channels, streams, and error handling.

## When to Use This Skill

- Building async Rust applications
- Implementing concurrent network services
- Using Tokio for async I/O
- Handling async errors properly
- Debugging async code issues
- Optimizing async performance

## Core Concepts

### 1. Async Execution Model

```
Future (lazy) → poll() → Ready(value) | Pending
                ↑           ↓
              Waker ← Runtime schedules
```

### 2. Key Abstractions

| Concept    | Purpose                                  |
| ---------- | ---------------------------------------- |
| `Future`   | Lazy computation that may complete later |
| `async fn` | Function returning impl Future           |
| `await`    | Suspend until future completes           |
| `Task`     | Spawned future running concurrently      |
| `Runtime`  | Executor that polls futures              |

## Supervised tasks

Keep project runtime and feature pins. Avoid introducing Tokio when an existing
synchronous loop already owns the operation. For Tokio services, assign one
supervisor to each subscription. It owns the cancellation source, task handle,
shutdown deadline and cleanup disposition. The Fabric skill `async-patterns`
provides an end-to-end subscriber example where installed.

When a window closes or consent is revoked, stop admission before awaiting
completion. A timed-out join is incomplete cleanup. Retain the handle until
termination is observed. A late provider result needs its original job,
generation and permission checked again before dispatch.

See [worked examples](references/details.md) for bounded concurrency, channels
and shutdown. Read only the relevant section.

## Best Practices

### Do's

- **Use `tokio::select!`** - For racing futures
- **Prefer channels** - Over shared state when possible
- **Use `JoinSet`** - For managing multiple tasks
- **Instrument with tracing** - For debugging async code
- **Handle cancellation** - Check `CancellationToken`

### Don'ts

- **Don't block** - Never use `std::thread::sleep` in async
- **Release blocking guards before awaiting** - Review lock order and cancellation for intentionally held async guards
- **Don't spawn unboundedly** - Use semaphores for limits
- **Don't ignore errors** - Propagate with `?` or log
- **Don't forget Send bounds** - For spawned futures
