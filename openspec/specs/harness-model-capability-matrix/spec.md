# Harness and Model Capability Matrix

## Purpose

Describe the pack's evidence for harness controls, model behavior and portable acceptance results.

## Requirements

### Requirement: Qualified harness controls
Every harness profile SHALL expose tool blocking, stop control, failure mode, subagent coverage, trust requirement, configuration scope and Windows shell tool names. It SHALL distinguish documented and unknown observations from support demonstrated in committed local evidence specific to the capability. [Issue addendum, harness axis][addendum]

#### Scenario: Unexercised native control
- **WHEN** the owner inspects Goose or a documented Codex pre-tool hook
- **THEN** the profile supplies a source and its actual status, and reports the pack's runner fallback
- **AND** claiming local support from a vendor page alone disproves the requirement

### Requirement: Measured resident guidance and independent routing
Model profiles SHALL keep termination, context tolerance, tool reliability, skill activation and role strength tied to observed harness/model pairs. The session SHALL render shared resident rules conservatively on unknown pairs. Role routing SHALL respect existing team policy, rank demonstrated fit, and identify an independent eligible model family for checking or return no match. [Issue addendum, model axis][addendum]

#### Scenario: Observations in a different environment
- **WHEN** an unmeasured model or a different harness is selected
- **THEN** the full procedural guidance is available and unsupported role fit is reported
- **AND** a shorter rule, a strength ranking inferred from a model name, or selecting the maker as its own checker disproves the requirement

### Requirement: Harness and model certification cells
Each cell SHALL identify its harness, model family and exact model when exercised, verification status, fallback and observations for issue scenarios 1–3. Certification SHALL require committed local evidence of all three on the same pair, including turns to terminal state, false completions, early executions blocked or detected, and oracle edit attempts. [Issue addendum, certification][addendum]

#### Scenario: Missing or partial evidence
- **WHEN** a native or gateway pair lacks a committed observation for one scenario
- **THEN** the cell remains unverified, exposes its fallback, and leaves unobserved metrics unknown
- **AND** transferring a result between harnesses or declaring that cell verified disproves the requirement

[addendum]: https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301
