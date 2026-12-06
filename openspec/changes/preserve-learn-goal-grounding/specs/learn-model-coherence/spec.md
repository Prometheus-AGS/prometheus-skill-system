## ADDED Requirements

### Requirement: Learn Goal grounds web evidence through Firecrawl v2

The shared and packaged Learn Goal entry points SHALL query v2 web search and retain only citable web hits, with misconception hits identified separately.

#### Scenario: Successful normal and misconception queries

- **WHEN** Firecrawl returns v2 web hits for a subject and its misconceptions
- **THEN** the corpus includes their URLs, summaries and distinct misconception flags alongside existing local evidence

#### Scenario: Web evidence is unavailable

- **WHEN** the key is absent, a request fails or the service returns an invalid shape
- **THEN** the corpus retains local evidence and omits unverified web results

### Requirement: The Codex Learn Goal prompt follows the installed pack

Codex prompt registration SHALL reference the installed pack-owned Learn Goal skill, including its collision alias, and preserve user-owned prompts.

#### Scenario: Refresh from a different checkout

- **WHEN** the registration checkout differs from the installed skill
- **THEN** the generated prompt reads the installed SKILL.md and its bundled grounder

#### Scenario: Missing managed installation

- **WHEN** no managed Learn Goal skill is installed
- **THEN** refresh removes a stale pack-generated prompt and preserves a custom prompt
