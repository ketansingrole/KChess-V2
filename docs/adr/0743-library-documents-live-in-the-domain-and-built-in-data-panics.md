# 0743. Library documents live in the domain, and unreadable built-in data panics

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
No one service owns the library documents: the contracts read `patterns` and `constants` (the
argument checks) and `documents`; the store decodes stored documents with `documents`; and the
rules corpus pins them. [0252](0252-library-documents-read-as-written.md) records how the documents
are read. The built-in data (themes, openings, lessons, training tables) is part of the program,
and a test reads every file.

## Decision
The library documents stay in `kchess-domain` (`misc`). Built-in data is parsed with a function
that panics on a file that does not read, rather than leaving a page silently empty: a bad file is
a broken build, not a state to show.

## Consequences
New built-in data goes through `parse` and into the test that reads every file. Moving the
documents into one service would cut off the other readers.

## Where
- `crates/kchess-domain/src/misc.rs`: the module list
- `crates/kchess-domain/src/embedded.rs`: `parse`, `the_built_in_data_reads`
