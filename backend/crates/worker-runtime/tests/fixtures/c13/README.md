# Phase C13 fixtures

Captured read-only on 2026-12-06 with
`User-Agent: rf-platform-atlas/0.1`; no authentication, no API key.

## `atlas/`

| File | Source | Notes |
|---|---|---|
| `probes-pl-page1.json` | `GET https://atlas.ripe.net/api/v2/probes/?country_code=PL&status=1&page_size=3`, `status=2`, `status=3` | Three recorded probes (630 Connected, 4480 Disconnected, 150 Abandoned), one per status, merged into a two-page envelope with `count: 830`. Real rows were obtained one status at a time so the fixture stays small. |
| `probes-pl-page2.json` | same endpoint, second row per status | Three recorded probes (651 Connected, 10087 Disconnected, 519 Abandoned). |
| `probes-429.json` | synthetic | Body shape for HTTP 429; the worker only inspects the status code. |
| `probes-schema-drift.json` | synthetic | A response row without `id`; the parser must reject the page without writing. |

The full 830/831-row Poland pages are intentionally not checked in. Tests
synthesize the multi-page payload locally and never contact `atlas.ripe.net`.

Snapshot observed while capturing the samples: 831 total Poland probes,
285 connected, 45 disconnected, 398 abandoned, 80 written off, 23 never
connected; 14 connected anchors.
