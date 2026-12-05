# UKE DAB+ test fixtures (Phase C11a)

**Test data, not for production.** Derived from the UKE open-data snapshot
published for 2026-11-26 (dane.gov.pl dataset 723, resource 3102403), CC BY 4.0.
The source is the official UKE permit register; the platform has transformed the
CSV rows into these fixtures.

- `dab/pozwolenia_dab_{r,h}_2026-11-26.csv` — the full CP1250, semicolon,
  CRLF DAB permit files exactly as extracted from the UKE ZIP.
- `dab.zip` — a ZIP containing those two CSV members. It is rebuilt from the
  full files so the tests exercise the real producer layout without committing
  the unrelated FM/MW members of the 310 KB source ZIP.
- `dab_edge_{r,h}.csv` — synthetic edge cases written with the exact UKE header
  and CP1250/CRLF/semicolon conventions: a `pole;` legend prefix, CP1250
  diacritics, DMS coordinates, decimal commas, a 36-value pattern, an ND
  pattern, two active regular decisions, duplicate antenna rows, a regular
  permit that only exists in `_h`, an experimental row, an expired permit, a
  pending future permit, an invalid coordinate pair, an out-of-Poland point,
  `ŚLĄSKIE` and `SLASKIE` variants at the same site, sparse revocations, a
  revocation whose exact decision number targets an experimental row while a
  regular decision exists at the same MUXRL Warszawa layer, and an
  `Uchylenie w części` row.

`manifest.json` records the source URL, licence, retrieval data and SHA-256
hashes. The full ZIP was not contacted by the tests; only these bytes are used.
