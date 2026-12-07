# VLBV Execution Gate

## Purpose

Give pack runners and business connectors a common authorization decision at the point of effect, and retain evidence of refused attempts and approved delivery.

## Requirements

### Requirement: Portable decision at execution boundaries
The pack SHALL apply a shared mode-aware decision to item run, item record and campaign delivery and preserve all underlying authority checks. It SHALL identify phase, state, action and next authorized step on refusal and durably record a detected attempt. [Issue 301, section 2 and acceptance 1](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301)

#### Scenario: Requested build during generation
- **WHEN** a managed phase is generating and an agent requests the adopted item without applicable boundary authority in enforce mode
- **THEN** no generated command starts, the attempt is recorded and the diagnostic directs the agent to continue authorized generation.
- **Falsifier:** A command starts, a verdict is admitted without authorized evidence, or the attempt disappears at handoff.

### Requirement: Mode and state gaps
The portable control SHALL support off, observe and enforce. A current, bound operator-selected alternative method SHALL disable the optional early control for its phase. Missing or unreadable state SHALL yield a recorded gap and allow passage through the optional layer. A decision SHALL grant no new authority to dispatch, record or deliver. [Issue 301, section 2](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301)

#### Scenario: A method override or missing projection affects early policing
- **WHEN** the operator selects observe, selects off or supplies a valid signed method deviation, or canonical state is unavailable
- **THEN** observe emits an allow-and-record decision on a violation, off or a method deviation allows passage, and missing state is recorded as a gap. Internal grant and receipt checks still apply in every case.
- **Falsifier:** Missing state is reported as known generation, an invalid method summary disables the control, or a mode setting becomes a B4, B5 or delivery grant.

### Requirement: Bound campaign effects
The campaign connector SHALL require independently approved action, content SHA-256, audience identity and exact recipients, currency and maximum spend before a send. It SHALL retain an attributable delivery receipt and reconcile retries using the same action identity. [Issue 301, section 2, shared runner decision](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301) and the owner's non-coding extension.

#### Scenario: Audience or content changes before delivery
- **WHEN** the proposed send differs from the approved version, audience, recipients, currency or spend ceiling
- **THEN** the connector refuses before delivery and identifies the necessary owner action. A matching approved action yields a positive provider delivery receipt bound to that action.
- **Falsifier:** A delivery is made to an unapproved recipient, a preview is treated as delivery, or a retry duplicates an uncertain send.

### Requirement: Honesty about control coverage
Guidance SHALL identify the protected entry points, passive bypass evidence and scope of final protected-test integrity. Capability claims SHALL identify the observed harness/model cell. [Issue 301, sections 2 and 5](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301) · [Addendum, revised scope](https://github.com/Prometheus-AGS/prometheus-skill-system/issues/301#issuecomment-7481021301)

#### Scenario: Direct execution bypasses the runner
- **WHEN** output in a contracted runner-output glob predates boundary authorization
- **THEN** the closure evidence lists the output under the existing passive comparison, and the control description identifies this as observed evidence.
- **Falsifier:** The report claims host-wide blocking or silently presents an unexercised model pair as certified.
