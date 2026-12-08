# TavernGym 37.2 card data (in progress)

[Back to AutoTavern](../README.md) · [37.0.2 update](PATCH_37.0.2.md)

The 37.2 port (client **37.2.0.258741**) is applied in units. This file records the card
table side. The first unit appends the cards that are new in 37.2 to
`crates/taverngym/data/cards.json`; it does not change any existing card, pool or rule, and
the table still reports client **37.0.2.256589** and server rules **37.0.2**.

## Data sources

| Build | Client | hsdata revision | `CardDefs.Bacon.xml` sha256 |
|---|---|---|---|
| 256589 (previous) | 37.0.2.256589 | [`31b034c26f24b8a66ece845ffd03c1ca397b9a02`](https://github.com/HearthSim/hsdata/tree/31b034c26f24b8a66ece845ffd03c1ca397b9a02) | `103890e791863c743dd4b873e4cb789b711543ba839f923f677ebba6d672ff5a` |
| 258741 (target) | 37.2.0.258741 | [`8c093abc86107af758da6cb5147849f806f9ceb2`](https://github.com/HearthSim/hsdata/tree/8c093abc86107af758da6cb5147849f806f9ceb2) | `21ff5b0d517f806552abea190476bd203c68076c9572a624897449c7a2505074` |

- Base table: `crates/taverngym/data/cards.json` at commit `1c2086a` (3,983 cards, sha256
  `7a02d10794cf80c56fa77b1dd235d49b892c8d3e31c2cf56887f696e2cf922a6`), written by
  `tools/gen_carddb.py` from the 253216 content pack and the 37.0.2 overlay.
- The converter checks both XML files against these hashes and fails on a mismatch or an
  unlisted build.

## Converter

The converter lives in the hs_bg repository (`port/`, rules in `port/RULES.md`). It reads
the two XML builds, the base table and per-build pool corrections. Run it from the hs_bg
root, with the XML files at `data/hsdata/<build>/CardDefs.Bacon.xml`:

```
.venv/Scripts/python.exe -m port.convert convert --from 256589 --to 258741 \
    --base <AutoTavern>/crates/taverngym/data/cards.json \
    --out  <AutoTavern>/crates/taverngym/data/cards.json --apply new_cards
.venv/Scripts/python.exe -m port.convert report --from 256589 --to 258741 \
    --base <AutoTavern>/crates/taverngym/data/cards.json
```

- `--base` and `--out` may be the same file; the output goes through a temporary file and
  replaces the table only on success.
- Running it again on its own output gives the same bytes (cards already in the table are not
  appended twice).
- The last line of `convert` prints the table length and the fingerprint of its ids.
- `report` writes the version difference report (`port/reports/258741.md` / `.json` in
  hs_bg) with the engine's scripted / implemented status for each card. Rebuild the Python
  extension before running it.

`tools/gen_carddb.py` refuses to write or `--check` a table whose meta has a `port` key:
regenerating from the content pack would drop the 37.2 cards.

## Unit 1: new cards only

- **310 new cards** appended after the 3,983 existing ones, in id order: minion 284,
  tavern_spell 21, hero 2, hero_power 2, spell 1. The table now has 4,293 cards.
- The existing 3,983 card lines are unchanged, byte for byte and in the same order, so a
  `CardId` saved with the 37.0.2 table still names the same card.
- New cards enter no pool (`pools: []`, `pool_tag: 0`, `reachable: false`). Their other
  fields are the 258741 values.
- meta keeps every existing key and value, including `client_version`, `server_patch` and
  `hsdata_commit`. Only `count` changes. A `port` object records the builds, the applied
  scope (`["new_cards"]`), the deferred change counts, the length and the fingerprint.

## Deferred changes

| Change | Count | Unit |
|---|---|---|
| Engine-read field changes of existing cards (stats, tiers, text, keywords, ...) | 499 fields (200 cards) | 3 (values and texts of existing scripts) |
| Pool membership changes (structure rules + corrections, 37.2 ban list) | 462 members | 2 (rule settings, ban list) |
| New keywords `KEYWORD_RESILIENT` (10 cards) and `BACON_MISSION` (24 cards) | — | 4 (new mechanics, `Kw` support) |
| Removed cards | 0 | — |

The new keyword names are already in the `keywords` field of the appended cards; the engine
has no `Kw` bit for them yet and ignores them. The per-card list of deferred field and pool
changes is in the hs_bg report.

The converter review round changed the rules below and the report (rules in hs_bg
`port/RULES.md`). Deferred field changes went from 519 to 499; the appended card lines did not
change, only `meta.port.deferred.fields`.

- `tw_types`, `tw_weight` and `tw_min_minions` are compared only when the card enters the
  `timewarp` pool by the structure rules in either build; a build where it is not a member
  uses the values its tags give. A card that only enters or leaves the pool is a pool change,
  not a `tw_*` change.
- Trinket `assoc` keeps the trinket's own races and drops only `ABERRATION` (the engine reads
  only `assoc` when it offers trinkets).
- The report lists two more groups: cards whose structure-rule pools changed while the final
  pools (after corrections) did not, and cards whose `@` variant split differs between enUS
  and zhCN.

## Published tables

A saved state carries the fingerprint of the table it was written with. The engine also
reads states saved with a table in `PUBLISHED_TABLES` (`crates/taverngym/src/cards.rs`)
when that table is the start of the current one.

| Table | Length | Fingerprint |
|---|---|---|
| 37.0.2 (published) | 3,983 | 10833040883741191591 |
| 37.2 unit 1 (this table) | 4,293 | 15581736401994400628 |

Rule: when the next version is appended to this table, add `(4293, 15581736401994400628)`
to `PUBLISHED_TABLES` in that change, so states saved with this table keep loading. Take
the values from the converter's last output line. Only append; do not reorder or remove
existing cards.

The table may hold at most **32,767 cards** (`CardDb::MAX_TABLE`): Timewarped Nellie's Ship
stores a crew card's position + 1 in a 15-bit counter slot. `CardDb::from_json` rejects a
larger table.
