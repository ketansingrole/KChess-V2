# 0729. A release version is YEAR.MONTH.COUNTER without zero padding, and only that form is read

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Release versions go into Cargo manifests and the update manifests, which both need valid semver.
Semver forbids leading zeros, so a zero-padded month (`2026.01.0`) is not a version. Tags are the
version after a `v`.

## Decision
A version is `YEAR.MONTH.COUNTER` in the UTC release month (2026.10.0, 2026.10.1, 2026.11.0),
without zero padding. `Version::parse` returns none for anything else: two or four parts, a
pre-release suffix (`2026.10.1-beta`), a padded number (`2026.01.0`), a year that is not four
digits starting `20`, or a month outside 1 to 12. `of_tag` accepts a tag with or without the `v`
and ignores surrounding space; `of_release_tag` accepts exactly `v` and the version.

## Consequences
A change to the format must keep every version valid semver for Cargo and the update manifests, and
keep versions ordered as releases are.

## Where
- `crates/kchess-delta/src/version.rs`: `Version`, `Version::parse`, `Version::of_tag`, `Version::of_release_tag`, `Version::next`
