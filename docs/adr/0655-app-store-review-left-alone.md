# 0655. A Mac App Store release is not submitted while App Review still holds another version

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Publishing a release stages its version in App Store Connect and submits it for review. While
another version is with Apple, submitting replaces it and its review starts again. A version is
with Apple while it waits for review, is in review, or is approved and not yet released, and also
while its review submission is still open: rejected with Apple's questions unresolved, which the
developer answers in the same submission.

On 2026-11-27, 2026.11.3 had been rejected and Apple's questions were still open in its
submission when 2026.11.10 was published. The version's state alone (`REJECTED`) said App Review
had nothing, so publishing would have submitted 2026.11.10 in its place.

## Decision
`cargo xtask app-store-review <versions.json> <submissions.json>` reads what `asc versions list`
and `asc review submissions-list` answer and prints the version App Review has with its state, or
nothing. A version is with Apple when its `appStoreState` is one of `VERSION_WITH_APPLE`; failing
that, when a review submission's `state` is one of `SUBMISSION_OPEN` (until it is complete or
cancelled). A submission names no version unless asked to, so the version it holds is taken to be
the newest one not on the store (`newest_version_off_the_store`). When anything is printed,
`app-store-publish.yml` submits nothing and says which version is with Apple; the newest tag is
submitted by hand once that version is out.

## Consequences
The workflow never restarts a review in progress, at the cost of a release waiting for a manual
run. `newest_version_off_the_store` relies on `asc versions list` answering newest first; if the
submission's own version is ever read (by asking for it), that guess goes. A new App Store state
that means Apple still has the version belongs in one of the two lists, or the guard misses it.
`a_rejected_version_with_its_review_unresolved_is_with_apple` holds the 2026-11-27 case.

## Where
- `tooling/xtask/src/review_guard.rs`: `VERSION_WITH_APPLE`, `SUBMISSION_OPEN`, `with_apple`, `newest_version_off_the_store`
- `.github/workflows/app-store-publish.yml`: Leave a review in progress alone
- `docs/app-store.md`
