# UKE DVB-T/T2 test fixtures (Phase C11b)

**Test data, not for production.** Derived from the UKE open-data snapshot
published for 2026-11-26 (dane.gov.pl dataset 994, resource date 2026-11-30),
CC BY 4.0. The source is the official UKE television permit register; the
platform has transformed the CSV rows into these fixtures.

- `dvb.zip` — the full 2026-11-30 dataset-994 ZIP exactly as published
  (`pozwolenia_ntc_{r,h}_2026-11-26.csv`, CP1250, semicolon, CRLF).
- `dvb_edge_{r,h}.csv` — synthetic edge cases written with the exact UKE header
  and CP1250/CRLF/semicolon conventions: MUX8 VHF 7 MHz `DVB-T/T2`, UHF 8 MHz
  `DVB-T2`, `DVB-T`, both experiments, `MUX Litwa`, local `MUXL`, decimal
  commas, DMS coordinates, duplicate antenna rows, sparse full and partial
  revocations, a regular decision that only exists in `_h`, and invalid or
  out-of-Poland coordinates.

`manifest.json` records the source URL, licence, retrieval data and SHA-256
hashes. The tests never contact the live API or ZIP.
