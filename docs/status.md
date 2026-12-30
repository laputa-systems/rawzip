# Status

Handoff record, 2026-12-30 wind-down. Main at handoff: `e00fd88577a957079f428b76834730d122fa9311`; the commit adding this record touches only this file and the `AGENTS.md` map.

## Shipped

Releases are git tags on `master`. rawzip is not published to a registry; consumers pin a tag or revision.

| Tag | Commit | Changes |
| --- | --- | --- |
| `v0.6.0` | `b38611b` | Git archive compatibility: `ZipFileBuilder::known_entry` writes local CRC, compressed and uncompressed sizes with data-descriptor flag clear and no descriptor; raw `internal_attributes`, `external_attributes`, `version_made_by`, `version_needed` overrides; `dos_datetime` and `auto_extended_timestamp`; local extended-timestamp extra; ZIP64 EOCD version-made-by is the max over entries; reader getters for version and internal attributes. |
| `v0.7.0` | `a7a9f07` | Breaking default: ZIP64 extras, `version_needed` 45 and the ZIP64 EOCD record trigger only on values strictly greater than `0xFFFFFFFF` / `0xFFFF`. `utf8_flag(bool)` override; `DosDateTime::from_raw`. |
| `v0.7.1` | `c930bb3` | Writer fix: an abandoned entry no longer shifts the central directory names and comments of later entries. |
| `v0.7.2` | `cca8696` | Upstream v0.5.3 reader fixes: `ExtraFieldId::WINDOWS_NT_SECURITY_DESCRIPTOR` is `0x4453`; `Interrupted` reads are retried; `read_exact_at` forwards through wrappers and `MutexReader` takes one lock; the locator comment probe no longer forces a re-read of the ZIP64 locator. `ba5cd20` pins the descriptor field ID with a test. |

CI builds with the Forge backend (`5868d69`..`9588199`, PR #21): both workflows install `kache` and `forge`, restore and save the Forge store, and fail rather than fall back to LLVM. Linux builds run in `alpine:3.24` with `nightly-2026-11-09-aarch64-unknown-linux-musl` through `.github/forge-run.sh`, because the published Linux Forge plugin links against a musl-hosted rustc.

Open work is recorded as typed `work/tickets/RAWZ-N` records (PR #23); none is open.

## In flight

None. No open pull requests, branches or worktrees.

## Blocked

None.

## Next steps

- Consumers (xgit) pin rawzip by git tag. `v0.7.2` is the newest tag; `v0.7.0` changed the ZIP64 thresholds to strict `>`.
- Track `upstream/master` (nickbabcock/rawzip) for new fixes; the fork keeps the local `upstream` remote for that.

## Resuming

- The repository lives at `~/repos/laputa-systems/rawzip` on sentry and threadripper.
- `make test` runs `cargo test --all-features`; `make lint` runs `CARGO_BUILD_WARNINGS=deny cargo check --all-targets --all-features`; `CARGO_CMD=forge` builds with Forge where it is installed.
- Core and alloc tiers: `cargo build --no-default-features --target x86_64-unknown-none`, and with `--features alloc`.
- The toolchain is pinned to `nightly-2026-11-09`; the MSRV is 1.85, so avoid nightly-only syntax.
- A release bumps `Cargo.toml` and `CHANGELOG.md` in a `chore(release): rawzip X.Y.Z` commit, adds an annotated `vX.Y.Z` tag, and pushes `master` and the tag.
- `.cargo/config.toml` sets the local `rustc-wrapper` to `kache`; CI selects `forge` instead.
