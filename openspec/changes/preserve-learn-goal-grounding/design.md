## Context

The signed 1.24.0 generation and the December 5 working copy agree byte for byte. Both Full 1.25.0 source copies and both generated packages contain the older protocol. Each Learn Goal entry point resolves its grounder relative to SKILL.md.

## Goals

Preserve the December 5 bytes, the fallback to local evidence and the established Full release process. Keep prompt refresh independent of the checkout used to register it.

## Decisions

Use the two reviewed source files and regenerate the distribution. The installed Codex catalog reads the pack-managed flat skill in ~/.agents/skills. Registration will look for the generation marker at the canonical name and then at the installer’s collision alias. If neither exists, remove a stale generated Learn Goal prompt. Preserve operator-owned prompts.

## Risks and rollback

An older retained checkout or a foreign skill can have the same name. Exercise both in a disposable home, read the actual generated prompt and execute its targeted grounder against the offline December 5 responses. Keep the currently active global generation in place.
