//! The Teams page in the whole app, over the real core and `fake_lichess`: the account's teams
//! and messages read from Lichess once it signed in, and a request to join that reaches Lichess
//! with its message. The page's own behaviour (searching, a team's lists, joining, leaving and a
//! leader's tools, and its failures) is tested in its crate, `kchess-page-teams`, over a
//! scripted core.
