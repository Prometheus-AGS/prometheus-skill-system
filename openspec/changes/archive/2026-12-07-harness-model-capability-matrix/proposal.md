# Proposal

## Why

A harness can document a permission mechanism without the pack ever exercising it. KBD needs to distinguish those claims, report observed process outcomes for an exact harness and model, and give every unverified pair a usable fallback. [Issue 301 addendum, principles and certification](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301)

## What Changes

- Add Goose and evidence-qualified control, trust, scope, coverage and Windows shell fields to the existing harness profiles.
- Track measured model behavior with the tested harness, model and evidence. Use it to render resident rules and to select eligible models within team policy.
- Define native and gateway certification cells for the three issue scenarios. Preserve unknown values and the portable runner/goal-checker fallback.

## Capabilities

### New Capabilities

- `harness-model-capability-matrix` records harness controls, model observations, and comparable certification results.

## Impact

The existing harness doctor, VLBV session-start guidance, and team model selection consume the profiles. Existing runner authorization and final Git integrity remain the enforcement surfaces.
