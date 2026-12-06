## Why

Full 1.25.0 lost the December 5 Firecrawl repair. Its Learn Goal script silently returns only local material on a successful v2 response. Codex prompt registration also embeds a source checkout whose version can drift from the installed pack.

## What Changes

Restore the reviewed grounding script to Full and Learn distributions. Register the Codex Learn Goal prompt against the installed, pack-owned skill. Qualify the patch offline before publication.

## Capabilities

### Modified Capabilities

- `learn-model-coherence` — retain citable web and misconception evidence and route the installed prompt to its grounding script.

## Impact

Full 1.25.1 and Learn 1.6.3. The global installation remains a separate operator decision.
