---
type: reference
title: LAN face contract
description: Deferred opt-in HTTP face for the pre-cutover iOS phone client (kept outside the core format-5 cutover).
resource: src/lan.rs
tags: [reference, lan, contract, network, deferred]
timestamp: 2026-12-01
---

# LAN face contract (deferred outside core cutover)

> **Status:** Deferred outside the core format-5 Bot/Room/Record cutover so the
> desktop + CLI core can cut over cleanly without maintaining a parallel HTTP
> and iOS surface in lockstep (see
> [open-questions.md](../domain/open-questions.md#lan-phone-face-and-mobile-approvals)
> and [status.md](../architecture/status.md#bot-model-cutover)). The contract
> below describes the pre-cutover LAN face shipped in `src/lan.rs`.

The LAN face is the opt-in network view of the local user workspace, hosted
inside the per-user collaboration service
([collaboration.md](../architecture/collaboration.md)). A paired phone reads
Rooms and appends records through the CLI `send` command, so delivery and
known-author rules stay under one owner. The [desktop app](app.md) remains the
local face; pre-cutover payload field names (`roles`, free-form `author`) in
the current binary are tracked in
[status.md](../architecture/status.md#bot-model-cutover).

## Enabling and pairing

The face is off until `tearoom collab pair [--port <port>]` starts the service
if needed, listens on `port` (default `7761`, override `TEAROOM_LAN_PORT`), and
prints one address and one single-use six-digit code (valid 5 minutes, refused
after 5 failed attempts; a new `collab pair` replaces it). The face and its
tokens survive service restarts (`service status` reports `lan`).

Exchanging the code returns a 32-byte bearer token stored on the phone and kept
on the Mac only as a SHA-256 hash. Removing `lan.json` from the service state
directory disables the face and revokes every token.

## Endpoints

All requests and responses are JSON with permissive CORS headers (the bearer
token, not origin, is the authority):

```text
POST /v1/pair   {"code": "<6 digits>"}
              → {"token": "<64 hex>", "workspace": "<name>"}
GET  /v1/rooms                → {"rooms": [dashboard room…]}
GET  /v1/records?room=<room>&after=<e seq>
                              → {"records": [Record…]}
POST /v1/send   {"room": "<room>", "text": "<text>",
                 "author": "<known author>", "key": "<idempotency key>",
                 "to": ["<bot>", …]}   (room, text, key required)
              → {"record": Record, "warning": "<message>" | null}
OPTIONS *                     → 204 with CORS headers
```

`room` accepts immutable `id` or unique `title`; `after` takes `e<seq>` or an
integer. `POST /v1/send` invokes CLI `send --idempotency-key`; if the record
saves but service activation fails, it still returns `200` with `record` and
`warning`. Errors return `{"error": "<message>"}` with `400` (malformed/refused),
`401` (missing/unknown token), `403` (rejected pairing), `404` (unknown room or
route), `405`, `408`/`413`/`431` (headers 16 KiB, bodies 1 MiB), or `500`.

## Reading contract, threat model, and refusals

The phone polls `records` with its own `after` boundary (2.5 s cadence); the
Store keeps no cursor. Plain HTTP + bearer token is scoped strictly to the
user's trusted LAN — do not expose the token outside trusted devices; TLS is
the named follow-up if the face ever leaves a trusted LAN. Refused on purpose:
a second append implementation inside the face, SSE/push channels, mDNS
discovery, and terminal PTY streaming over HTTP.
