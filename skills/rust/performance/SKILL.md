---
license: MIT
name: performance
description: >
  Evaluate Rust performance changes against matched workloads, hardware and
  behavioral evidence. Use for hot paths, memory retention, synchronization,
  allocator selection, release profiles and latency claims. Defer performance
  claims when measurements or the target profile are missing.
language: rust
metadata:
  version: '1.0.0'
  tags: "rust, patterns"
---

# Rust performance decisions

Start with the user-visible result. Record the suspected cost, a no-change
baseline, candidate, supported profile, budget and rollback trigger before
measurement. Keep source, fixture and environment identities with each trial.
Follow `prometheus-rust-workspace` for command authority. At B0–B3 inspect
existing evidence only. New profiling and benchmark runs require a named
entry in the B4 packet or an authorized affected B5 repair.

## Select the right clock

| Claim | Observation required |
|---|---|
| Faster feedback | Time from the same user event to the first visible preview |
| Faster execution | Time to the independently observed effect, separately from dispatch and acknowledgement |
| Faster completion | Time to the verified final state, with failed and uncertain outcomes counted separately |
| Lower runtime overhead | Equivalent protocol, queue, policy and verification work with artificial waits disabled |
| Lower resource cost | CPU per successful task, idle and peak memory, retention, throughput and queue bounds for the stated process tree |

Use a common validated clock or stay within a clock domain. Calculate an
interval **per trial** before computing p50, p95 and maxima. Pair equivalent
runs before calculating differences. Never subtract unrelated percentiles or
add overlapping waits. Preserve raw samples, missing values and reasons,
timeouts, failures and control results. Separate artificial provider latency,
token pacing, render delays, authorization waits and actual runtime work.

For example, a preview median moving from 2,435 to 2,030 ms is 405 ms earlier
feedback. An action acknowledgement moving from 2,460 to 2,467 ms offers no
evidence of faster effects. Neither observation establishes desktop performance
on another host. A Linux parser benchmark cannot qualify an Apple Silicon app.

## Compare one hypothesis at a time

| Decision | Evidence to gather before adopting it |
|---|---|
| Allocator | Compare the project default and a supported candidate in the application binary. Include latency, peak and retained footprint, threads, startup, platform support and packaging. Do not impose a process-wide allocator from a library. |
| Lock | Compare short synchronous sections, message passing or an async lock using measured contention and hold duration. Preserve poisoning, fairness and cancellation requirements. Release blocking guards before suspension. |
| Release profile | Match the shipping target and features. Compare LTO, codegen units and stripping independently against the current profile. Include binary size, build cost and debugging needs. Preserve project pins and development profiles. |
| Inlining and layout | Verify branch frequency and hot call sites first. Treat `#[cold]` and `#[inline(never)]` as hypotheses. A retry path may be common during recovery. |
| Memory access | Compare a direct slice, iterator or chunked path. Handle tails explicitly and preserve bounds checks where the input contract requires them. |

## Choose ownership deliberately

Borrow for a scoped read. Move when the caller relinquishes ownership.
`std::mem::take(&mut jobs)` replaces a vector with its default and transfers
the old allocation. Use it only when an empty replacement is correct, including
on cancellation. A clone of a vector of bytes copies its elements.
`Arc::clone(&state)` increments the strong reference count and points to
the same allocation. Account for atomic contention and prolonged retention.
An independent snapshot can be justified when shared mutable state would
change the observed revision.

Prefer safe initialization compatible with the project's minimum Rust version.
For Rust 1.63 or later, a fixed-size transform can use `std::array::from_fn`.

```rust
fn scale(input: &[f32; 256], factor: f32) -> [f32; 256] {
    std::array::from_fn(|index| input[index] * factor)
}
```

Do not introduce nightly APIs or unsafe initialization for speculative speed.
Any unsafe alternative requires a measured reason and explicit initialization,
ownership, panic and cleanup obligations.

## Report the decision

Record baseline and candidate revision, target, toolchain, feature set,
workload, repetitions, latency intervals, resource deltas, missing data and
the effect oracle. Reject a faster path that weakens authorization, drops
work or changes the expected result. Withhold a claim when the observed
difference is below measurement resolution or the comparison is unmatched.
