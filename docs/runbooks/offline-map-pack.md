# Offline map pack — ToS gate decision (2026-12-18)

**Decision date:** 2026-12-18
**Status:** Gated — **offline tile caching not implemented** in the web app.

## Sources checked

- OpenFreeMap Terms of Service: <https://openfreemap.org/tos/> — **Last Updated:
  December 17, 2026** (Hyperknot Software Kft., Hungary; covers
  `https://openfreemap.org` and the public tile service
  `https://tiles.openfreemap.org`).
- OpenStreetMap copyright and ODbL 1.0 licence:
  <https://www.openstreetmap.org/copyright> — map data © OpenStreetMap
  contributors, licensed under the Open Database License (ODbL).
- Repository context: the map uses OpenFreeMap positron/dark styles via
  `VITE_MAP_STYLE_LIGHT_URL` / `VITE_MAP_STYLE_DARK_URL`; tiles, glyphs,
  sprites and style JSON are fetched from `tiles.openfreemap.org` at runtime.

## OpenFreeMap ToS limits for offline downloads (2026-12-17 text)

The ToS User Conduct section forbids automated data collection from the
service **except** for offline downloads as described below. The Offline
Downloads section states that an app may let users download areas for offline
use only if each download is:

- **at most 3,000 tiles and at most 50 MB**;
- made with **at most 4 parallel requests**, or with MapLibre Native's
  built-in offline download at its default settings;
- **sent with a unique User-Agent identifying your app**.

Larger areas or long routes must be split into several separate,
user-started downloads, each within those limits; anything else requires
contacting `info@openfreemap.org`. Changes to the terms are posted on the ToS
page with a new updated date.

## OSM / ODbL attribution and licence analysis

OpenStreetMap data is licensed under **ODbL 1.0**, which requires attribution
(“© OpenStreetMap contributors”) and, for a publicly used derived database,
ShareAlike compliance. The current web map always shows active-layer
attributions together with the always-present OpenFreeMap / OpenStreetMap
basemap entry (`© autorzy OpenStreetMap (ODbL) · OpenFreeMap.`), and the PNG
map snapshot always draws the OpenFreeMap / OpenStreetMap basemap attribution
plus any active-layer attribution strings into its footer even when no data
layer is active. Caching
tiles locally for offline display would not remove the attribution obligation,
and any offline copy would still be subject to OpenStreetMap's attribution/ODbL
rules as well as OpenFreeMap's contractual ToS limits above. OpenFreeMap also supplies
style, glyph and sprite assets alongside vector tiles; caching them offline
would fall under the same ToS restrictions.

## Decision

**Offline tile caching is not implemented.** OpenFreeMap permits offline
downloads only when each request is sent with a **unique User-Agent
identifying the app**. This is a browser/web application: browser JavaScript
and service workers cannot set the `User-Agent` header (it is a forbidden
header controlled by the browser/network stack). The web build therefore
cannot satisfy that condition, so tile/style/glyph/sprite caching for an
offline map pack must not ship.

- No offline map pack controls are exposed in the UI.
- The service worker keeps its navigation-only `/offline.html` fallback and
  does **not** cache map tiles, styles, glyphs, sprites or API responses.
- The Wave 3 IndexedDB API cache remains unchanged and already excludes
  `/api/v1/map/tiles/*`; it stores only allowlisted JSON API responses.
- The „Dane lokalne” dialog carries a static Polish note explaining that
  offline map tiles are unavailable because OpenFreeMap requires a unique app
  User-Agent the browser cannot set.
- No scraping, spoofing, header-injection or cache-workaround is implemented.

## Future options (out of scope for this task)

If offline maps become a requirement, re-open this gate with one of:

1. **Self-hosted tiles/style** — run our own tile pipeline and infrastructure,
   where we control the User-Agent and can document licence/attribution.
2. **Native app** — use MapLibre Native's built-in offline download, which can
   send a unique application User-Agent and respects the 3,000-tile/50 MB and
   4-parallel-request limits.
3. **Licensed provider** — a commercial tile/style provider whose terms
   explicitly permit browser-side offline caching.

Each option needs a fresh legal/licence review and a new task; none is
implemented here.
