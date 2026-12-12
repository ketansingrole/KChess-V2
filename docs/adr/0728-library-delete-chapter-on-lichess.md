# 0728. A chapter is deleted on Lichess only while the study is as it was downloaded, and the study is linked again afterwards

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The chapter on Lichess that matches a local chapter is the one at the same place in the study as it
was downloaded, because chapters took their ids by place. That holds only while no chapter was
moved, added or removed since (`structure_changed`). Another window can download the study again
between the request to delete and the local write, and then the chapter's id may name another
chapter.

## Decision
`on_lichess` finds the chapter's cloud copy, its id on Lichess and the downloaded PGN, and refuses
(download the study again) when the structure changed. After Lichess deletes the chapter, the local
write checks that the study's chapter ids and downloaded PGN are still those asked of Lichess, and
fails otherwise. When they are, it removes the chapter and marks the study as linked again
(`MarkCloud` with the remaining chapters and the downloaded PGN without that chapter as the
baseline), so it keeps uploading.

## Consequences
A change to chapter deletion must keep the check before the local removal and re-link the cloud
copy to the remaining chapters, or the study stops uploading.

## Where
- `crates/kchess-core/src/facade/library.rs`: `on_lichess`, `LibraryApi::delete_cloud_chapter`
