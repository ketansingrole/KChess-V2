//! A plan that refuses the chosen effort, after the explanation's access renewed the tokens: the
//! refusal is recorded without bringing back the refresh token the renewal used up, and only for
//! the effort it refused; once refused, the effort is no longer sent. A wrong puzzle move is
//! explained with the engine's reply to it.
