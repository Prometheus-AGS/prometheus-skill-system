# Independent Verification Oracles

## Purpose

Separate oracle authorship from implementation, preserve adopted verification files at local certification, and bind passing observations to the declared rejection and its actual receipt.

## Requirements

### Requirement: Isolated oracle author
An oracle author SHALL receive the adopted scenario contract only, after production is complete. The orchestrator SHALL select a distinct model family when team policy permits and record the actual route. [Correction](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481322709) · [Addendum](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301)

#### Scenario: Independent author receives the packet
- **WHEN** the completed phase requests a scenario author
- **THEN** the packet identifies the verified contract and selected scenario, and the author receives no production checkout, diff or maker transcript. A request before completion is refused.

### Requirement: Adopted oracle files at certification
Final local Git certification SHALL detect changes to declared adopted feature and step files, including paths outside the conventional test tree, and require exact independently signed approval. An amendment to the adopted contract SHALL use the canonical signed amendment writer. [Issue 301 section 3](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301)

#### Scenario: Oracle renamed outside the original directory
- **WHEN** a candidate renames or changes an adopted file without its matching test-change approval
- **THEN** certification refuses and its manifest template identifies the actual old and new paths and commit identities. A matching signed approval can clear that diff.

### Requirement: Mechanically observed rejection
The recorder SHALL require the declared rejection outcome on the exact adopted control receipt before accepting a new PASS. [Issue 301 section 3 and scenario 3](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301)

#### Scenario: Control completes with the wrong result
- **WHEN** a control produces a different exit or signed output from the adopted rejection
- **THEN** PASS is refused irrespective of the recorder's summary, and the original observation remains available.
