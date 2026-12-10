said-data = { $text }

core-a-blunder = A blunder
core-a-clock-is-0-to-180-minutes = A clock is 0 to 180 minutes with an increment of 0 to 180 seconds.
core-a-file-with-that-name-is-already = A file with that name is already there. Choose another name.
core-a-game-database-is-not-on-lichess = A game database is not on Lichess.
core-a-game-from-a-set-up-position = A game from a set-up position must be a casual challenge to a player.
core-a-game-link-has-no-opponent = A game link has no opponent.
core-a-games-moves-could-not-be-read = A game's moves could not be read.
core-a-kchess-core-is-already-running-for = A KChess core is already running for this profile.
core-a-mistake = A mistake
core-a-move-in-this-line-cant-be-played = A move in this line can't be played
core-a-move-is-already-being-sent = A move is already being sent.
core-a-repertoire-line-must-be-its-uci = A repertoire line must be its UCI moves.
core-a-repertoires-name-must-be-1-to = A repertoire's name must be 1 to 200 characters.
core-a-saved-credential-could-not-be-read = A saved credential could not be read. Reconnect your account.
core-a-saved-game-was-played-as-which = A saved game was played as "{ $color }", which is neither white nor black.
core-a-study-can-contain-up-to-64 = A study can contain up to 64 chapters.
core-a-study-chapter-holds-no-game = A study chapter holds no game.
core-a-study-must-keep-at-least-one = A study must keep at least one chapter.
core-a-tablebase-file-did-not-download-correctly = A tablebase file did not download correctly. Try again.
core-a-tablebase-probe-failed = A tablebase probe failed.
core-aborted = Aborted
core-account-was-logged-out = Account was logged out.
core-activity-correspondence-moves =
    { $moves ->
         [one] Played { $moves } move
        *[other] Played { $moves } moves
    } in { $games ->
         [one] { $games } correspondence game
        *[other] { $games } correspondence games
    }
core-activity-created-study = Created the study { $name }
core-activity-draws =
    { $count ->
         [one] { $count } draw
        *[other] { $count } draws
    }
core-activity-failed-puzzles =
    { $count ->
         [one] Failed { $count } puzzle
        *[other] Failed { $count } puzzles
    }
core-activity-finished-correspondence = Finished correspondence games: { $score }
core-activity-gained-followers =
    { $count ->
         [one] Gained { $count } follower
        *[other] Gained { $count } followers
    }
core-activity-joined-team = Joined the team { $name }
core-activity-losses =
    { $count ->
         [one] { $count } loss
        *[other] { $count } losses
    }
core-activity-played-games =
    { $count ->
         [one] Played { $count } { $perf } game: { $score }
        *[other] Played { $count } { $perf } games: { $score }
    }
core-activity-posted-in = Posted in { $name }
core-activity-practised = Practised { $name }
core-activity-puzzle-runs =
    { $count ->
         [one] Played { $name }: { $count } run, best { $best }
        *[other] Played { $name }: { $count } runs, best { $best }
    }
core-activity-ranked =
    { $games ->
         [one] Ranked #{ $rank } in { $name } · { $games } game
        *[other] Ranked #{ $rank } in { $name } · { $games } games
    }
core-activity-ranked-top =
    { $games ->
         [one] Ranked #{ $rank } in { $name } (top { $percent }%) · { $games } game
        *[other] Ranked #{ $rank } in { $name } (top { $percent }%) · { $games } games
    }
core-activity-solved-and-failed =
    { $solved ->
         [one] Solved { $solved } puzzle, failed { $failed }
        *[other] Solved { $solved } puzzles, failed { $failed }
    }
core-activity-solved-puzzles =
    { $count ->
         [one] Solved { $count } puzzle
        *[other] Solved { $count } puzzles
    }
core-activity-started-following = Started following { $name }
core-activity-streamed = Streamed on Lichess
core-activity-supported-lichess =
    { $months ->
         [one] Supported Lichess for { $months } month
        *[other] Supported Lichess for { $months } months
    }
core-activity-took-part-in-simul = Took part in the simul { $name }
core-activity-wins =
    { $count ->
         [one] { $count } win
        *[other] { $count } wins
    }
core-against-opponent-how = Against { $opponent } · { $how }.
core-alpha-cephei = Alpha Cephei
core-already-has = { $name } already has { $wanted }.
core-an-argument-of-could-not-be-written = An argument of { $method } could not be written.
core-an-engine-search-is-already-active = An engine search is already active.
core-an-inaccuracy = An inaccuracy
core-analysis-is-unavailable-during-a-live-lichess = Analysis is unavailable during a live Lichess game.
core-analysis-is-unavailable-until-your-lichess-game = Analysis is unavailable until your Lichess game status is verified.
core-analysis-is-unavailable-while-you-play-in = Analysis is unavailable while you play in a Lichess arena.
core-another-build-runs-this-profiles-core = Another build of KChess { $core } runs this profile's core. Quit it to open this app.
core-another-database-is-named = Another database is named “{ $name }”.
core-another-import-is-running-wait-for-it = Another import is running. Wait for it or cancel it first.
core-another-kchess-core-still-holds-this-profile = Another KChess core still holds this profile.
core-another-program-is-using-the-file = Another program is using the file. Close it, then try again.
core-another-release-runs-this-profiles-core = KChess { $core } runs this profile's core; this app is { $client }.
core-attachment-cancelled = Attachment cancelled.
core-band-20-to-39-moves = 20–39 moves
core-band-40-to-59-moves = 40–59 moves
core-band-60-moves-or-more = 60 moves or more
core-band-much-stronger = Much stronger (+200 or more)
core-band-much-weaker = Much weaker (−200 or less)
core-band-similar = Similar (±49)
core-band-stronger = Stronger (+50 to +199)
core-band-under-20-moves = Under 20 moves
core-band-weaker = Weaker (−199 to −50)
core-best-move = Best move
core-blunder = Blunder
core-bottom-player-ran-out-of-time = Bottom player ran out of time
core-brilliant-move = Brilliant move
core-cancel-the-download-before-deleting-puzzles = Cancel the download before deleting puzzles.
core-cancel-the-import-into-this-database-first = Cancel the import into this database first.
core-cancelled-2 = Cancelled.
core-challenge-sent-waiting-for-acceptance = Challenge sent. Waiting for acceptance…
core-change-your-lichess-preferences-such-as-kid = change your Lichess preferences, such as kid mode
core-change-your-studies-on-lichess = change your studies on Lichess
core-chapter-structure-changed-upload-a-new-cloud = Chapter structure changed. Upload a new cloud copy instead.
core-chatgpt-connection-could-not-be-saved = ChatGPT connection could not be saved.
core-chatgpt-plan-use-was-not-allowed = ChatGPT plan use was not allowed.
core-chatgpt-registration-did-not-finish = ChatGPT registration did not finish.
core-chatgpt-returned-a-different-registration = ChatGPT returned a different registration.
core-chatgpt-sign-in-could-not-be-verified = ChatGPT sign-in could not be verified.
core-chatgpt-sign-in-failed-try-again = ChatGPT sign-in failed. Try again.
core-chatgpt-sign-in-timed-out = ChatGPT sign-in timed out.
core-chatgpt-sign-in-was-cancelled = ChatGPT sign-in was cancelled.
core-chatgpt-was-disconnected-during-the-sign-in = ChatGPT was disconnected during the sign-in.
core-cheat-detected = Cheat detected
core-check = Check!
core-checking-lichess-for-an-ongoing-game = Checking Lichess for an ongoing game…
core-checkmate = Checkmate
core-checkmate-well-done = Checkmate — well done!
core-chess-com-could-not-be-reached-try = Chess.com could not be reached. Try again later.
core-chess-com-sent-an-answer-kchess-cannot = Chess.com sent an answer KChess cannot read.
core-chess-com-sent-more-than-kchess-reads = Chess.com sent more than KChess reads.
core-choose-a-database-or-name-a-new = Choose a database, or name a new one.
core-choose-a-file-outside-kchesss-own-folder = Choose a file outside KChess's own folder.
core-choose-a-game-database = Choose a game database.
core-choose-a-pgn-pgn-zst-pgn-bz2 = Choose a .pgn, .pgn.zst, .pgn.bz2, .zip or .7z file.
core-choose-a-players-games = Choose a player's games.
core-choose-a-study-or-name-a-new = Choose a study, or name a new one.
core-choose-another-database-to-copy-them-into = Choose another database to copy them into.
core-choose-the-games-or-a-search = Choose the games, or a search.
core-choose-the-stockfish-executable-with-the-file = Choose the Stockfish executable with the file picker.
core-choose-whose-games-to-explore = Choose whose games to explore.
core-choose-your-games-or-a-players-games = Choose Your games or a player's games.
core-clock-session = Clock session
core-close = Close
core-cloud-evaluation-is-off-turn-it-on = Cloud evaluation is off. Turn it on in Settings › Cloud evaluation first.
core-coach-allows-mate = Allows mate.
core-coach-allows-mate-in = Allows mate in { $moves }.
core-coach-fork = { $verb ->
        [missed] Missed { $san }, forking { $targets }.
       *[allows] Allows { $san }, forking { $targets }.
    }
core-coach-look-for-a-fork = Look for a fork.
core-coach-look-for-a-pin = Look for a pin.
core-coach-look-for-the-most-forcing-move = Look for the most forcing move.
core-coach-loses-material = Loses { $points ->
            [one] { $points } point
           *[other] { $points } points
        } of material.
core-coach-loses-piece = Loses the { $role ->
            [pawn] pawn
            [knight] knight
            [bishop] bishop
            [rook] rook
            [king] king
           *[queen] queen
        } to { $san }.
core-coach-missed-mate = Missed mate.
core-coach-missed-mate-in = Missed mate in { $moves }.
core-coach-missed-winning-material = Missed { $san }, winning { $points ->
            [one] { $points } point
           *[other] { $points } points
        } of material.
core-coach-missed-winning-piece = Missed { $san }, winning the { $role ->
            [pawn] pawn
            [knight] knight
            [bishop] bishop
            [rook] rook
            [king] king
           *[queen] queen
        }.
core-coach-pin = { $verb ->
        [missed] Missed the { $role ->
            [pawn] pawn
            [knight] knight
            [bishop] bishop
            [rook] rook
            [king] king
           *[queen] queen
        }'s pin of { $pinned } to { $behind }.
       *[allows] Allows the { $role ->
            [pawn] pawn
            [knight] knight
            [bishop] bishop
            [rook] rook
            [king] king
           *[queen] queen
        }'s pin of { $pinned } to { $behind }.
    }
core-coach-points-of-material = { $points ->
        [one] { $points } point
       *[other] { $points } points
    } of material
core-coach-something-is-undefended = Something is undefended.
core-coach-there-is-a-forced-mate = There is a forced mate.
core-coach-there-is-material-to-win = There is material to win.
core-comma-listed = { $what }, { $more }
core-connect-a-lichess-account-in-settings-accounts = Connect a Lichess account in Settings › Accounts to use the opening explorer.
core-connect-in-kchess-to-pair-them = Connect @{ $name } in KChess to pair them.
core-connect-your-lichess-account-in-settings-accounts = Connect your Lichess account in Settings › Accounts first.
core-connection-cancelled = Connection cancelled
core-connection-interrupted-reconnect-to-recover = Connection interrupted. Reconnect to recover your game.
core-connection-interrupted-reconnecting = Connection interrupted. Reconnecting…
core-core-closed = Core closed.
core-could-not-answer-the-core = Could not answer the core.
core-could-not-be-loaded-check-your-connection = { $what } could not be loaded. Check your connection.
core-could-not-be-loaded-try-again-shortly = { $what } could not be loaded. Try again shortly.
core-could-not-check-the-voice-model = Could not check the voice model.
core-could-not-copy-the-games = Could not copy the games.
core-could-not-create-a-staging-folder = Could not create a staging folder.
core-could-not-create-an-id = Could not create an id.
core-could-not-create-the-credential-key = Could not create the credential key.
core-could-not-create-the-databases-folder = Could not create the databases folder.
core-could-not-create-the-stockfish-folder = Could not create the Stockfish folder.
core-could-not-create-the-tablebases-folder = Could not create the tablebases folder.
core-could-not-create-the-theme-template = Could not create the theme template.
core-could-not-create-the-voice-folder = Could not create the voice folder.
core-could-not-delete-kchesss-data = Could not delete KChess's data.
core-could-not-delete-the-stockfish-folder = Could not delete the Stockfish folder.
core-could-not-delete-the-tablebases = Could not delete the tablebases.
core-could-not-delete-the-voice-model = Could not delete the voice model.
core-could-not-download-asked-kchess-to-slow = Could not download { $what }: { $from } asked KChess to slow down. Try again in a minute.
core-could-not-download-check-your-connection-then = Could not download { $what }. Check your connection, then try again.
core-could-not-download-did-not-answer-as = Could not download { $what }: { $from } did not answer as expected. Try again later.
core-could-not-download-is-having-trouble-try = Could not download { $what }: { $from } is having trouble. Try again later.
core-could-not-download-it-is-larger-than = Could not download { $what }: it is larger than expected. Try again later.
core-could-not-download-took-too-long-to = Could not download { $what }: { $from } took too long to answer. Check your connection, then try again.
core-could-not-extract-the-stockfish-archive = Could not extract the Stockfish archive.
core-could-not-keep-a-tablebase-file = Could not keep a tablebase file.
core-could-not-load-arenas-of =
    Could not load arenas of { $team }{ $why ->
         [login] . Connect the account again to allow it.
         [rate] . Lichess asked to slow down.
        *[other] .
    }
core-could-not-load-swiss-events-of =
    Could not load Swiss events of { $team }{ $why ->
         [login] . Connect the account again to allow it.
         [rate] . Lichess asked to slow down.
        *[other] .
    }
core-could-not-load-the-teams-of =
    Could not load the teams of @{ $account }{ $why ->
         [login] . Connect the account again to allow it.
         [rate] . Lichess asked to slow down.
        *[other] .
    }
core-could-not-lock-the-profile = Could not lock the profile.
core-could-not-make-the-stockfish-executable-runnable = Could not make the Stockfish executable runnable.
core-could-not-measure-the-databases = Could not measure the databases.
core-could-not-open-the-database = Could not open the database.
core-could-not-open-the-game-database = Could not open the game database.
core-could-not-open-the-profile-folder = Could not open the profile folder.
core-could-not-open-the-puzzle-database = Could not open the puzzle database.
core-could-not-open-the-sign-in-callback = Could not open the sign-in callback.
core-could-not-open-the-themes-folder = Could not open the themes folder.
core-could-not-publish-the-voice-model = Could not publish the voice model.
core-could-not-reach-lichess = Could not reach Lichess
core-could-not-read-a-lichess-game = Could not read a Lichess game.
core-could-not-read-or-save-the-credential = Could not read or save the credential key.
core-could-not-read-that-file = Could not read that file.
core-could-not-read-that-filter = Could not read that filter.
core-could-not-read-the-download = Could not read the download.
core-could-not-read-the-engine-executable = Could not read the engine executable.
core-could-not-read-the-extracted-stockfish-archive = Could not read the extracted Stockfish archive.
core-could-not-read-the-installed-engine = Could not read the installed engine.
core-could-not-read-the-puzzle-database = Could not read the puzzle database.
core-could-not-read-the-review = Could not read the review.
core-could-not-read-the-stockfish-archive = Could not read the Stockfish archive.
core-could-not-read-the-voice-model-archive = Could not read the voice model archive.
core-could-not-record-the-players-download = Could not record the player's download.
core-could-not-record-the-stockfish-version = Could not record the Stockfish version.
core-could-not-record-the-voice-model = Could not record the voice model.
core-could-not-refresh-showing-the-saved-lookup = Could not refresh. Showing the saved lookup.
core-could-not-remove-kchesss-key-from-the = Could not remove KChess's key from the system keychain. Unlock it and try again.
core-could-not-replace-the-stockfish-executable = Could not replace the Stockfish executable.
core-could-not-replace-the-voice-model = Could not replace the voice model.
core-could-not-replay-your-games-for-insights = Could not replay your games for insights.
core-could-not-save-a-tablebase-file = Could not save a tablebase file.
core-could-not-save-the-chapter = Could not save the chapter.
core-could-not-save-the-database = Could not save the database.
core-could-not-save-the-download = Could not save the download.
core-could-not-save-the-game = Could not save the game.
core-could-not-save-the-games-there = Could not save the games there.
core-could-not-save-the-games-there-choose = Could not save the games there. Choose a file in a folder.
core-could-not-save-the-notifications = Could not save the notifications.
core-could-not-save-the-players-games = Could not save the player's games.
core-could-not-save-the-repertoire-notes = Could not save the repertoire notes.
core-could-not-save-the-review = Could not save the review.
core-could-not-save-the-run = Could not save the run.
core-could-not-save-the-session = Could not save the session.
core-could-not-save-the-settings-there = Could not save the settings there.
core-could-not-save-the-study = Could not save the study.
core-could-not-save-the-voice-history = Could not save the voice history.
core-could-not-send-a-command-to-the = Could not send a command to the engine.
core-could-not-send-the-answer = Could not send the answer.
core-could-not-stage-the-stockfish-download = Could not stage the Stockfish download.
core-could-not-stage-the-stockfish-executable = Could not stage the Stockfish executable.
core-could-not-stage-the-stockfish-version = Could not stage the Stockfish version.
core-could-not-stage-the-voice-model = Could not stage the voice model.
core-could-not-start-a-connection = Could not start a connection.
core-could-not-start-the-download = Could not start the download.
core-could-not-start-the-engine = Could not start the engine.
core-could-not-start-the-import = Could not start the import.
core-could-not-start-the-lichess-sign-in = Could not start the Lichess sign-in.
core-could-not-start-the-stockfish-download = Could not start the Stockfish download.
core-could-not-unpack-the-voice-model = Could not unpack the voice model.
core-could-not-write-the-games = Could not write the games.
core-could-not-write-the-opening-tree = Could not write the opening tree.
core-could-not-write-the-position-index = Could not write the position index.
core-could-not-write-the-settings = Could not write the settings.
core-create-and-join-tournaments = create and join tournaments
core-custom-themes-could-not-be-read = Custom themes could not be read.
core-database-worker-failed = Database worker failed.
core-decline-a-challenge-sent-to-you-instead = Decline a challenge sent to you instead.
core-did-not-start = Did not start
core-does-side-attack = { $side ->
        [white] Does White attack { $square }?
       *[black] Does Black attack { $square }?
    }
core-download-cancelled = Download cancelled.
core-download-the-study-again-before-deleting-its = Download the study again before deleting its chapters on Lichess.
core-draw =
    { $how ->
         [stalemate] Draw by stalemate
         [agreement] Draw by agreement
         [time] Draw on time
        *[none] Draw
    }
core-draw-agreed = Draw agreed
core-draw-held-by = { $how ->
        [stalemate] Draw held — stalemate
        [insufficient] Draw held — insufficient material
        [repetition] Draw held — threefold repetition
       *[fifty] Draw held — fifty-move rule
    }
core-draw-offered = Draw offered
core-draw-result = Draw
core-drawn-by = { $how ->
        [stalemate] Draw — stalemate
        [insufficient] Draw — insufficient material
        [repetition] Draw — threefold repetition
       *[fifty] Draw — fifty-move rule
    }
core-dubious-move = Dubious move
core-empty-square = Empty
core-engine-assistance-is-unavailable-during-a-live = Engine assistance is unavailable during a live Lichess game.
core-engine-assistance-is-unavailable-until-your-lichess = Engine assistance is unavailable until your Lichess game status is verified.
core-engine-assistance-is-unavailable-while-you-play = Engine assistance is unavailable while you play in a Lichess arena.
core-engine-level-full-strength = { $name } · Full strength
core-engine-level-rated = { $name } · ~{ $elo }
core-engine-pipes-are-unavailable = Engine pipes are unavailable.
core-engine-search-cancelled = Engine search cancelled.
core-engine-search-superseded = Engine search superseded.
core-enough-imported-games = enough imported games
core-explanations-are-too-large = Explanations are too large.
core-explanations-are-unavailable-during-a-live-lichess = Explanations are unavailable during a live Lichess game.
core-explanations-are-unavailable-until-your-lichess-game = Explanations are unavailable until your Lichess game status is verified.
core-explanations-are-unavailable-while-you-play-in = Explanations are unavailable while you play in a Lichess arena.
core-fairy-stockfish-which-plays-this-variant-is = Fairy-Stockfish, which plays this variant, is missing.
core-far-off = Far off
core-fen-board-empty = The board is empty
core-fen-not-legal = This position is not legal
core-fen-not-valid = That is not a valid FEN
core-fen-one-king-each = Each side needs exactly one king
core-fen-pawns-on-back-rank = Pawns can't stand on the first or last rank
core-fen-side-not-to-move-in-check = The side not to move is in check
core-fen-too-many-pieces = Each side can have at most 16 pieces
core-fifty-move-rule = Fifty-move rule
core-file-could-not-be-written = { $name } could not be written: { $reason }
core-file-problem = { $name }: { $problem }
core-finish-the-game-on-the-board-before = Finish the game on the board before opening another.
core-finish-the-game-on-the-board-before-2 = Finish the game on the board before accepting another.
core-finish-the-live-game-on-the-board = Finish the live game on the board before opening another.
core-finish-your-game-before-watching-another = Finish your game before watching another.
core-follow-and-block-players = follow and block players
core-forks-allowed = Forks allowed
core-forks-missed = Forks missed
core-free-pieces-missed = Free pieces missed
core-game-aborted = Game aborted
core-game-database-closed = Game database closed.
core-game-database-stopped-retry-the-operation = Game database stopped. Retry the operation.
core-game-history-is-full-export-saved-games = Game history is full. Export saved games before making room for new games.
core-game-in-progress = Game in progress
core-game-over = Game over
core-game-started = Game started
core-github = GitHub
core-github-answered-stockfish-for-the-pinned = GitHub answered Stockfish { $tag } for the pinned { $tag2 }.
core-githubs-list-of-engine-games-could-not = GitHub's list of engine games could not be read.
core-good-move = Good move
core-has-every-month = { $name } has every month.
core-has-no-games-that-match = { $username } has no games that match.
core-horde-captured = Horde captured
core-import-cancelled = Import cancelled.
core-in-progress = In progress
core-inaccuracy = Inaccuracy
core-insights-stopped = Insights stopped.
core-insufficient-material = Insufficient material
core-interesting-move = Interesting move
core-invalid-answer-of = Invalid answer of { $method }.
core-invalid-audio = Invalid audio.
core-invalid-chapter-starting-position = Invalid chapter starting position.
core-invalid-computer-position-or-move-history = Invalid computer position or move history.
core-invalid-encrypted-credential = Invalid encrypted credential.
core-invalid-engine-command = Invalid engine command.
core-invalid-engine-output = Invalid engine output.
core-invalid-host-reply = Invalid host reply.
core-invalid-id = Invalid id.
core-invalid-kchess-credential-key = Invalid KChess credential key.
core-invalid-lichess-request = Invalid Lichess request.
core-invalid-lichess-url = Invalid Lichess URL.
core-invalid-rating = Invalid rating.
core-invalid-sign-in-address = Invalid sign-in address.
core-invalid-stockfish-download-metadata = Invalid Stockfish download metadata.
core-invalid-stockfish-release-metadata = Invalid Stockfish release metadata.
core-invalid-time-value = Invalid time value
core-invalid-voice-grammar = Invalid voice grammar.
core-invalid-voice-model-archive = Invalid voice model archive.
core-invalid-wikibooks-url = Invalid Wikibooks URL.
core-is-not-connected-connect-it-in-settings = @{ $wanted } is not connected. Connect it in Settings › Accounts.
core-its-lichess-login-is-unavailable = Its Lichess login is unavailable.
core-its-lichess-login-is-unavailable-reconnect = Its Lichess login is unavailable. Reconnect it in Settings › Accounts.
core-join-and-leave-teams = join and leave teams
core-kchess-cannot-play = KChess cannot play { $variant }.
core-kchess-cannot-show-variant-games-yet = KChess cannot show { $variant } games yet.
core-kchess-could-not-finish = KChess could not finish { $method }.
core-kchess-could-not-read-or-save-its = KChess could not read or save its data.
core-kchess-could-not-read-or-write-its = KChess could not read or write its data file.
core-kchess-does-not-play-this-variant = KChess does not play this variant.
core-kchess-is-closing = KChess is closing.
core-kchess-is-finishing-the-connection = KChess is finishing the connection and has been brought back to the front.
core-kchess-isnt-allowed-to-use-that-file = KChess isn't allowed to use that file or folder. Check its permissions, or choose another folder.
core-kchesss-data-file-is-damaged = KChess's data file is damaged.
core-kchesss-data-is-in-use-try-again = KChess's data is in use. Try again in a moment.
core-king-exploded = King exploded
core-king-reached-the-centre = King reached the centre
core-king-reached-the-eighth-rank = King reached the eighth rank
core-left-the-game = Left the game
core-lessons-advanced-tactics = Advanced tactics
core-lessons-checkmates = Checkmates
core-lessons-pawn-endgames = Pawn endgames
core-lessons-rook-endgames = Rook endgames
core-lessons-tactics = Tactics
core-lessons-the-basics = The basics
core-lichess = Lichess
core-lichess-added-no-chapters-a-study-holds = Lichess added no chapters. A study holds at most { $max_chapters } chapters.
core-lichess-added-only-of-chapters-a-study = Lichess added only { $added } of { $games } chapters. A study holds at most { $max_chapters } chapters.
core-lichess-asked-kchess-to-slow-down-try = Lichess asked KChess to slow down. Try again in a minute.
core-lichess-blocks-even-for-direct-challenges-the = Lichess blocks { $perf } ({ $label }) even for direct challenges. The Board API allows Blitz and slower — pick at least 3 minutes of estimated play (time + 40 × increment).
core-lichess-blocks-for-public-seeks-the-board = Lichess blocks { $perf } ({ $label }) for public seeks. The Board API allows Rapid and slower for matchmaking — add a username to challenge directly (Blitz allowed) or pick a longer control.
core-lichess-changed-the-arena-but-sent-details = Lichess changed the arena but sent details KChess could not read.
core-lichess-could-not-read-that-game = Lichess could not read that game.
core-lichess-created-the-arena-but-sent-details = Lichess created the arena but sent details KChess could not read.
core-lichess-created-the-broadcast-but-sent-details = Lichess created the broadcast but sent details KChess could not read.
core-lichess-did-not = Lichess did not { $what }.
core-lichess-did-not-accept-the-result = Lichess did not accept the result: reconnect your account.
core-lichess-did-not-create-the-study = Lichess did not create the study.
core-lichess-did-not-send-the-broadcast = Lichess did not send the broadcast.
core-lichess-did-not-send-the-moves = Lichess did not send the moves.
core-lichess-didnt-answer-in-time = Lichess didn't answer in time.
core-lichess-didnt-send-this-picture = Lichess didn't send this picture.
core-lichess-does-not-let-apps-play = Lichess does not let third-party apps play { $speed } games.
core-lichess-has-no-correspondence-leaderboard = Lichess has no correspondence leaderboard.
core-lichess-has-no-games-for = Lichess has no games for { $month }.
core-lichess-has-no-games-for-yet = Lichess has no games for { $wanted } yet.
core-lichess-has-no-such-game = Lichess has no such game.
core-lichess-has-no-such-thing = Lichess has no such thing.
core-lichess-has-not-yet-allowed-kchess-to = Lichess has not yet allowed KChess to { $scopes }. Reconnect to allow it.
core-lichess-holds-only-of-chapters-upload-again = Lichess holds only { $chapters_count } of { $wanted } chapters. Upload again to finish; your offline edits are kept.
core-lichess-isnt-working-right-now-try-again = Lichess isn't working right now. Try again shortly.
core-lichess-lets-apps-play-only-rapid-and-classical = Lichess lets third-party apps play only Rapid and Classical tournament games (this is faster).
core-lichess-lists-no-broadcast-games-to-download = Lichess lists no broadcast games to download.
core-lichess-login-is-unavailable-reconnect = Lichess login is unavailable. Reconnect in Settings › Accounts.
core-lichess-login-timed-out = Lichess login timed out.
core-lichess-login-was-not-completed = Lichess login was not completed.
core-lichess-may-have-answered-this-request-check = Lichess may have answered this request. Check the requests before answering again.
core-lichess-may-have-scheduled-these-games-check = Lichess may have scheduled these games. Check the list before scheduling them again.
core-lichess-may-have-sent-this-message-check = Lichess may have sent this message. Check the team's messages before sending it again.
core-lichess-may-have-sent-your-message-look = Lichess may have sent your message. Look at the chat before sending it again.
core-lichess-needs-permission-to-read-follows = Lichess needs your permission to read who this account follows.
core-lichess-no-longer-accepts-this-accounts-login = Lichess no longer accepts this account's login. Reconnect it.
core-lichess-no-longer-has-this-puzzle-race = Lichess no longer has this puzzle race: it keeps them for 30 minutes.
core-lichess-refused-this = Lichess refused this.
core-lichess-rejected-this-challenge-the-board-api = Lichess rejected this { $perf } ({ $label }) challenge: { $message }. The Board API allows Blitz and slower for direct challenges.
core-lichess-rejected-this-public-seek = Lichess rejected this public seek. The Board API allows Rapid and slower for matchmaking (Blitz and faster need a direct challenge). Pick a longer control or add a username.
core-lichess-returned-an-invalid-import-response = Lichess returned an invalid import response.
core-lichess-returned-an-invalid-leaderboard = Lichess returned an invalid leaderboard.
core-lichess-returned-an-invalid-ongoing-game-response = Lichess returned an invalid ongoing-game response.
core-lichess-saved-the-round-but-sent-details = Lichess saved the round but sent details KChess could not read.
core-lichess-saved-the-swiss-event-but-sent = Lichess saved the Swiss event but sent details KChess could not read.
core-lichess-sent-a-challenge-kchess-cannot-read = Lichess sent a challenge KChess cannot read.
core-lichess-sent-a-puzzle-kchess-could-not = Lichess sent a puzzle KChess could not read.
core-lichess-sent-an-analysis-request-kchess-cant = Lichess sent an analysis request KChess can't read.
core-lichess-sent-an-invalid-move-list = Lichess sent an invalid move list.
core-lichess-sent-an-oversized-stream-record = Lichess sent an oversized stream record.
core-lichess-sent-an-unexpectedly-large-response = Lichess sent an unexpectedly large response.
core-lichess-sent-an-unreadable = Lichess sent an unreadable { $what }.
core-lichess-sent-an-unreadable-broadcast = Lichess sent an unreadable broadcast.
core-lichess-sent-an-unreadable-cloud-evaluation = Lichess sent an unreadable cloud evaluation.
core-lichess-sent-an-unreadable-fide = Lichess sent an unreadable FIDE { $what }.
core-lichess-sent-an-unreadable-game-event = Lichess sent an unreadable game event. Reconnect to refresh the board.
core-lichess-sent-an-unreadable-game-record = Lichess sent an unreadable game record.
core-lichess-sent-an-unreadable-record = Lichess sent an unreadable { $what } record.
core-lichess-sent-an-unreadable-response = Lichess sent an unreadable response.
core-lichess-sent-an-unreadable-team-list = Lichess sent an unreadable team list.
core-lichess-sent-an-unreadable-tournament = Lichess sent an unreadable tournament.
core-lichess-sent-an-unreadable-tournament-clock = Lichess sent an unreadable tournament clock.
core-lichess-sent-an-unreadable-tv-record = Lichess sent an unreadable TV record.
core-lichess-sent-details-kchess-could-not-read = Lichess sent details KChess could not read.
core-lichess-stream-stalled-reconnecting = Lichess stream stalled. Reconnecting…
core-lichesss-list-of-games-could-not-be = Lichess's list of games could not be read.
core-listed = { $what } and { $more }
core-login-was-cancelled-by-logout = Login was cancelled by logout.
core-looking-for-an-opponent = Looking for an opponent…
core-looking-through-your-endgames-stopped = Looking through your endgames stopped.
core-lost-connection-check-your-network = Lost connection to Lichess. Check your network and reopen the game.
core-lost-connection-reconnect-to-recover = Lost connection to Lichess. Reconnect to recover the game.
core-lost-every-piece = Lost every piece
core-making-the-repertoire-stopped = Making the repertoire stopped.
core-manage-the-teams-you-lead = manage the teams you lead
core-masters-games-are-standard-chess-only = Masters games are standard chess only.
core-mates-allowed = Mates allowed
core-mates-missed = Mates missed
core-missing-cloud-chapter-identity-download-the-study = Missing cloud chapter identity. Download the study again first.
core-mistake = Mistake
core-name-the-new-chapter = Name the new chapter.
core-name-the-study = Name the study.
core-name-the-study-and-use-up-to = Name the study and use up to 64 valid chapters.
core-no = No
core-no-chess-com-player-is-called = No Chess.com player is called { $name }.
core-no-compatible-official-stockfish-download-was-found = No compatible official Stockfish download was found.
core-no-databases-folder = No databases folder.
core-no-engine-here-plays = No engine here plays { $variant }.
core-no-fide-player-has-the-id = No FIDE player has the id { $id }.
core-no-game-could-be-read-from-that = No game could be read from that PGN.
core-no-game-in-progress = No game in progress.
core-no-game-in-progress-find-another = No game in progress. You can find another game.
core-no-games-to-merge = No games to merge.
core-no-kchess-core-runs-for-this-profile = No KChess core runs for this profile.
core-no-kchess-window-can-answer-now = No KChess window can answer { $kind } now.
core-no-lichess-player-is-called = No Lichess player is called { $username }.
core-no-lichess-player-named = No Lichess player named "{ $player }".
core-no-moves-guessed = No moves guessed
core-no-pinned-stockfish-download-for-this-platform = No pinned Stockfish download for this platform.
core-no-such-lichess-user = No such Lichess user "{ $username }".
core-no-temporary-folder = No temporary folder.
core-no-token = No token: { $reason }
core-none-of-these-games-could-be-merged = None of these games could be merged.
core-not-a-picture-on-lichess = Not a picture on Lichess.
core-only-challenges-sent-to-you-can-be = Only challenges sent to you can be accepted.
core-only-chess-and-chess960-are-practised = Only chess and Chess960 are practised
core-only-the-first-theme-files-are-read = Only the first { $count } theme files are read.
core-opening-game = Opening game…
core-opening-popularity-could-not-be-loaded-check = Opening popularity could not be loaded. Check your connection.
core-opening-popularity-could-not-be-read = Opening popularity could not be read.
core-opening-popularity-returned-too-much-data = Opening popularity returned too much data.
core-opponent = Opponent
core-opponent-disconnected = Opponent disconnected…
core-opponent-moved = { $opponent } moved
core-opponent-offers-a-draw = { $opponent } offers a draw.
core-os-credential-encryption-is-unavailable = OS credential encryption is unavailable.
core-os-credential-storage-is-unavailable-unlock-the = OS credential storage is unavailable. Unlock the system keychain and retry.
core-piece-black-bishop = Black bishop
core-piece-black-king = Black king
core-piece-black-knight = Black knight
core-piece-black-pawn = Black pawn
core-piece-black-queen = Black queen
core-piece-black-rook = Black rook
core-piece-white-bishop = White bishop
core-piece-white-king = White king
core-piece-white-knight = White knight
core-piece-white-pawn = White pawn
core-piece-white-queen = White queen
core-piece-white-rook = White rook
core-pieces-left-hanging = Pieces left hanging
core-pins-allowed = Pins allowed
core-pins-missed = Pins missed
core-port-is-busy-close-what-uses-it = Port { $first_port } is busy. Close what uses it and retry.
core-position-lookup-could-not-be-saved = Position lookup could not be saved.
core-position-lookup-failed-check-your-connection-and = Position lookup failed. Check your connection and retry.
core-position-lookup-returned-an-illegal-move = Position lookup returned an illegal move.
core-position-lookup-returned-too-much-data = Position lookup returned too much data.
core-position-lookup-returned-unreadable-data = Position lookup returned unreadable data.
core-position-lookup-was-cancelled = Position lookup was cancelled.
core-position-lookups-are-unavailable-during-a-live = Position lookups are unavailable during a live Lichess game.
core-position-lookups-are-unavailable-until-your-lichess = Position lookups are unavailable until your Lichess game status is verified.
core-position-lookups-are-unavailable-while-you-play = Position lookups are unavailable while you play in a Lichess arena.
core-puzzle-database-contains-an-oversized-line = Puzzle database contains an oversized CSV line.
core-puzzle-import-cancelled = Puzzle import cancelled.
core-puzzle-service-closed = Puzzle service closed.
core-puzzle-service-stopped-retry-the-operation = Puzzle service stopped. Retry the operation.
core-random-bytes-are-unavailable = Random bytes are unavailable.
core-read = read
core-read-your-teams-private-details = read your teams' private details
core-reconnect-to-this-game-before = Reconnect to this game before { $what }.
core-reconnect-to-verify-before-assistance = Reconnect to verify the current game before using engine assistance.
core-reconnect-to-your-current-game-before-finding = Reconnect to your current game before finding another.
core-reconnect-to-your-current-game-before-opening = Reconnect to your current game before opening another.
core-reconnect-your-lichess-account-to-use-this = Reconnect your Lichess account to use this engine.
core-reconnecting = Reconnecting…
core-recovery-cancelled = Recovery cancelled.
core-resignation = Resignation
core-review-is-unavailable-during-a-live-lichess = Review is unavailable during a live Lichess game.
core-review-is-unavailable-until-your-lichess-game = Review is unavailable until your Lichess game status is verified.
core-review-is-unavailable-while-you-play-in = Review is unavailable while you play in a Lichess arena.
core-s-lichess-login-is-unavailable-reconnect-it = @{ $account }'s Lichess login is unavailable. Reconnect it in Settings › Accounts.
core-san-your-move = { $san }. Your move.
core-save-them-outside-kchesss-own-folder = Save them outside KChess's own folder.
core-schedule-bulk-pairings = schedule bulk pairings
core-send-private-messages = send private messages
core-share-this-computers-engine-on-lichess = share this computer's engine on Lichess
core-side-resigned = { $side ->
        [white] White resigned
       *[black] Black resigned
    }
core-side-to-play = { $side ->
        [white] White to play
       *[black] Black to play
    }
core-signed-in-to = Signed in to { $service }
core-some-way-off = Some way off
core-speech-recognition-stopped-try-again = Speech recognition stopped. Try again.
core-spot-on = Spot on
core-stalemate = Stalemate
core-stockfish = Stockfish
core-stockfish-archive-contains-a-link = Stockfish archive contains a link.
core-stockfish-archive-contains-an-unsupported-entry = Stockfish archive contains an unsupported entry.
core-stockfish-archive-could-not-be-extracted = Stockfish archive could not be extracted.
core-stockfish-archive-has-an-unsafe-path = Stockfish archive has an unsafe path.
core-stockfish-archive-is-unexpectedly-large = Stockfish archive is unexpectedly large.
core-stockfish-could-not-be-found-choose-one = Stockfish could not be found. Choose one in Settings › Chess engine.
core-stockfish-could-not-review-this-game = Stockfish could not review this game.
core-stockfish-did-not-exit-during-shutdown = Stockfish did not exit during shutdown.
core-stockfish-did-not-exit-the-previous-engine = Stockfish did not exit. The previous engine was retained.
core-stockfish-did-not-stop-retry-the-search = Stockfish did not stop. Retry the search.
core-stockfish-download-failed-its-sha-256-check = Stockfish download failed its SHA-256 check.
core-stockfish-download-was-incomplete = Stockfish download was incomplete.
core-stockfish-executable-was-missing-from-the-release = Stockfish executable was missing from the release.
core-stockfish-found-no-legal-move = Stockfish found no legal move.
core-stockfish-is-being-updated-retry-shortly = Stockfish is being updated. Retry shortly.
core-stockfish-level = Stockfish level { $level }
core-stockfish-ran-out-of-time = Stockfish ran out of time
core-stockfish-stopped-unexpectedly-choose-another-engine-or = Stockfish stopped unexpectedly. Choose another engine or retry.
core-stockfish-timed-out-retry-or-choose-another = Stockfish timed out. Retry or choose another engine.
core-stockfish-won = Stockfish won
core-stopped-before-the-game-ended = Stopped before the game ended
core-sync-was-cancelled = Sync was cancelled.
core-tablebases-cover-positions-with-up-to-seven = Tablebases cover positions with up to seven pieces and no castling rights.
core-tablebases-cover-standard-chess-atomic-and-antichess = Tablebases cover standard chess, Atomic and Antichess.
core-tcecs-latest-games-are-not-ready-to = TCEC's latest games are not ready to download yet. Try again later.
core-that-7z-could-not-be-read = That .7z could not be read.
core-that-7z-holds-no-pgn-file = That .7z holds no .pgn file.
core-that-7z-is-password-protected = That .7z is password-protected.
core-that-7z-needs-more-memory-than-kchess = That .7z needs more memory than KChess allows.
core-that-7z-uses-a-compression-kchess-cant = That .7z uses a compression KChess can't read.
core-that-challenge-is-for-another-player-not = That challenge is for another player, not @{ $account }.
core-that-challenge-is-no-longer-open = That challenge is no longer open.
core-that-challenge-was-already-accepted = That challenge was already accepted.
core-that-challenge-was-declined = That challenge was declined.
core-that-challenge-was-withdrawn = That challenge was withdrawn.
core-that-chapter-cannot-be-restored = That chapter cannot be restored.
core-that-chapter-cannot-be-saved = That chapter cannot be saved.
core-that-chapter-no-longer-exists = That chapter no longer exists.
core-that-database-is-gone = That database is gone.
core-that-database-is-not-on-this-computer = That database is not on this computer.
core-that-disk-is-read-only = That disk is read-only. Choose another folder.
core-that-file-is-not-a-kchess-settings = That file is not a KChess settings backup.
core-that-file-is-not-a-readable-pgn = That file is not a readable .pgn.bz2.
core-that-file-is-not-a-readable-pgn-2 = That file is not a readable .pgn.zst.
core-that-game-is-not-a-pgn = That game is not a PGN.
core-that-game-is-not-in-this-database = That game is not in this database.
core-that-game-is-not-on-lichess = That game is not on Lichess.
core-that-game-is-too-long-to-open = That game is too long to open.
core-that-game-names-no-event = That game names no event.
core-that-is-the-result-to-aim-for = That is the result to aim for here.
core-that-line-is-not-legal = That line is not legal.
core-that-material-is-not-one-a-game = That material is not one a game can have.
core-that-name-is-not-in-this-database = That name is not in this database.
core-that-name-isnt-allowed-there = That name isn't allowed there. Choose another name.
core-that-player-has-no-games-in-this = That player has no games in this database.
core-that-player-is-not-on-your-following = That player is not on your Following list.
core-that-position-cannot-be-explained = That position cannot be explained.
core-that-position-is-not-legal = That position is not legal.
core-that-search-is-of-another-database = That search is of another database.
core-that-study-cannot-be-restored = That study cannot be restored.
core-that-study-has-no-chapter-to-open = That study has no chapter to open.
core-that-study-is-too-large-to-import = That study is too large to import.
core-that-study-no-longer-exists = That study no longer exists.
core-that-zip-could-not-be-read = That .zip could not be read.
core-that-zip-holds-no-pgn-file = That .zip holds no .pgn file.
core-that-zip-is-password-protected = That .zip is password-protected.
core-the-answer-was-too-large-to-send = The answer was too large to send.
core-the-app-store-version-uses-the-stockfish = The App Store version uses the Stockfish it comes with.
core-the-broadcast-feed-stopped = The broadcast feed stopped.
core-the-broadcast-games = the broadcast games
core-the-broadcast-games-of-did-not-arrive = The broadcast games of { $month } did not arrive intact. Try again.
core-the-bulk-pairings-games-are-too-large = The bulk pairing's games are too large to download.
core-the-call-was-cancelled = The call was cancelled.
core-the-challenge-could-not-be-sent = The challenge could not be sent.
core-the-chapter-contains-an-illegal-move = The chapter contains an illegal move.
core-the-chapter-was-deleted-on-lichess-but = The chapter was deleted on Lichess, but the study changed here meanwhile. Download it again.
core-the-chatgpt-connection-is-too-large = The ChatGPT connection is too large.
core-the-chatgpt-connection-saved-in-this-profile = The ChatGPT connection saved in this profile could not be read.
core-the-cloud-study-changed-download-its-latest = The cloud study changed. Download its latest copy before uploading; your offline edits are kept.
core-the-connection-to-lichess-dropped = The connection to Lichess dropped.
core-the-cores-answer-to-could-not-be = The core's answer to { $method } could not be read.
core-the-credential-could-not-be-encrypted = The credential could not be encrypted.
core-the-credential-store-is-unavailable = The credential store is unavailable.
core-the-database-could-not-be-read-after = The database could not be read after its games were added.
core-the-database-could-not-be-read-after-2 = The database could not be read after saving.
core-the-database-could-not-be-read-after-3 = The database could not be read after the copy.
core-the-database-is-closed = The database is closed.
core-the-databases-could-not-be-read-try = The databases could not be read. Try again.
core-the-disk-is-full = The disk is full. Free some space, then try again.
core-the-disk-is-full-so-kchess-could = The disk is full, so KChess could not save.
core-the-downloaded-file-held-no-usable-puzzles = The downloaded file held no usable puzzles.
core-the-downloaded-stockfish-could-not-start-the = The downloaded Stockfish could not start. The previous engine was retained.
core-the-earlier-versions-files-could-not-be = The earlier versions' files could not be measured.
core-the-earlier-versions-files-could-not-be-2 = The earlier versions' files could not be removed.
core-the-engine-could-not-be-registered = The engine could not be registered.
core-the-engine-games = the engine games
core-the-engine-games-did-not-arrive-intact = The engine games did not arrive intact. Try again.
core-the-engine-gave-no-score-for-some-positions = The engine gave no score for some positions.
core-the-engine-stopped-after-an-internal-error = The engine stopped after an internal error.
core-the-engine-stopped-answering = The engine stopped answering.
core-the-engines-registration-could-not-be-saved = The engine's registration could not be saved.
core-the-engines-registration-saved-in-this-profile = The engine's registration saved in this profile could not be read.
core-the-feed-disconnected = The feed disconnected.
core-the-feed-ended-try-again = The feed ended. Choose Try again to reconnect.
core-the-feed-stopped-after-an-internal-error = The feed stopped after an internal error. Choose Try again to reconnect.
core-the-file-is-not-valid-json = The file is not valid JSON.
core-the-file-is-too-large = The file is too large.
core-the-file-is-too-large-for-that = The file is too large for that disk. Choose another folder.
core-the-file-or-folder-isnt-there = The file or folder isn't there: it may have been moved or deleted.
core-the-game-could-not-be-opened = The game could not be opened.
core-the-game-could-not-be-read = The game could not be read.
core-the-game-could-not-be-saved-try = The game could not be saved. Try again.
core-the-game-has-moved-on-open-it = The game has moved on. Open it to see where it stands.
core-the-games-could-not-be-copied-try = The games could not be copied. Try again.
core-the-games-could-not-be-deleted-try = The games could not be deleted. Try again.
core-the-games-could-not-be-read-try = The games could not be read. Try again.
core-the-games-could-not-be-saved-try = The games could not be saved. Try again.
core-the-games-stopped-after-an-internal-error = The games stopped after an internal error. Try again.
core-the-games-stopped-try-again = The games stopped. Try again.
core-the-host-answered-with-something-other-than = The host answered with something other than text.
core-the-host-closed-before-answering = The host closed before answering.
core-the-host-did-not-answer = The host did not answer { $kind }.
core-the-import-stopped-try-again = The import stopped. Try again.
core-the-kchess-core-could-not-say-it-started = The KChess core could not say it started.
core-the-kchess-core-could-not-start = The KChess core could not start: { $reason }
core-the-kchess-core-did-not-answer = The KChess core did not answer.
core-the-kchess-core-did-not-say-whether-it-started = The KChess core did not say whether it started: { $line }
core-the-kchess-core-did-not-start-in-time = The KChess core did not start in time.
core-the-kchess-core-is-closed = The KChess core is closed.
core-the-kchess-core-stopped = The KChess core stopped.
core-the-kchess-core-stopped-as-it-started = The KChess core stopped as it started.
core-the-kchess-core-stopped-as-it-started-with = The KChess core stopped as it started ({ $status }).
core-the-kchess-credential-key-is-unavailable-reconnect = The KChess credential key is unavailable. Reconnect your account.
core-the-lichess-games = the Lichess games
core-the-lichess-games-of-did-not-arrive = The Lichess games of { $month } did not arrive intact. Try again.
core-the-list-of-stockfish-releases = the list of Stockfish releases
core-the-lookup-failed = The lookup failed.
core-the-lookup-stopped = The lookup stopped.
core-the-master-game-could-not-be-loaded = The master game could not be loaded.
core-the-move-could-not-be-confirmed = The move could not be confirmed. Reconnect to check the server position.
core-the-names-could-not-be-merged-try = The names could not be merged. Try again.
core-the-offline-voice-model-could-not-load = The offline voice model could not load. Try again.
core-the-offline-voice-model-isnt-installed-download = The offline voice model isn't installed. Download it and try again.
core-the-old-profiles-accounts-are-not-a = The old profile's accounts are not a list.
core-the-old-profiles-games-are-not-a = The old profile's games are not a list.
core-the-opening-description-could-not-be-read = The opening description could not be read.
core-the-opening-description-returned-too-much-data = The opening description returned too much data.
core-the-os-credential-key-could-not-be = The OS credential key could not be saved. Retry login.
core-the-piece-black-bishop = the black bishop
core-the-piece-black-king = the black king
core-the-piece-black-knight = the black knight
core-the-piece-black-pawn = the black pawn
core-the-piece-black-queen = the black queen
core-the-piece-black-rook = the black rook
core-the-piece-white-bishop = the white bishop
core-the-piece-white-king = the white king
core-the-piece-white-knight = the white knight
core-the-piece-white-pawn = the white pawn
core-the-piece-white-queen = the white queen
core-the-piece-white-rook = the white rook
core-the-players-games-could-not-be-read = The player's games could not be read. Try again.
core-the-profile-import-stopped = The profile import stopped.
core-the-profile-is-unavailable = The profile is unavailable: { $reason }
core-the-profiles-lock-could-not-be-read = The profile's lock could not be read: { $reason }
core-the-profiles-size-could-not-be-read = The profile's size could not be read.
core-the-puzzle-database = the puzzle database
core-the-puzzle-database-is-already-downloading = The puzzle database is already downloading.
core-the-puzzle-database-isnt-downloaded-yet-download = The puzzle database isn't downloaded yet. Download it to train offline.
core-the-read-stopped = The read stopped.
core-the-repertoire-check-stopped = The repertoire check stopped.
core-the-reviews-start-is-not-a-legal-position = The review's start is not a legal position.
core-the-saved-study-library-is-damaged-its = The saved study library is damaged. Its data has been preserved; restore a backup before editing studies.
core-the-search-failed = The search failed.
core-the-search-stopped = The search stopped.
core-the-seek-ended-try-again = The seek ended. Try finding a game again.
core-the-settings-are-not-an-object = The settings are not an object.
core-the-setup-is-not-a-legal-position = The setup is not a legal position.
core-the-socket-could-not-open = The socket could not open: { $reason }
core-the-socket-folder-is-unavailable = The socket folder is unavailable: { $reason }
core-the-stockfish-download-is-not-from-the = The Stockfish download is not from the official release.
core-the-stockfish-release-has-no-sha-256 = The Stockfish release has no SHA-256 digest, so it cannot be verified.
core-the-study-could-not-be-saved = The study could not be saved.
core-the-study-library-is-full-export-and = The study library is full. Export and remove a study before saving another.
core-the-tablebases = the tablebases
core-the-tablebases-are-already-downloading = The tablebases are already downloading.
core-the-tablebases-are-still-downloading = The tablebases are still downloading.
core-the-token-could-not-be-written = The token could not be written: { $reason }
core-the-tournament-report-is-too-large = The tournament report is too large.
core-the-voice-model = the voice model
core-the-voice-model-is-still-downloading = The voice model is still downloading.
core-the-voice-model-took-too-long-to = The voice model took too long to load. Try again.
core-the-voice-model-was-deleted = The voice model was deleted.
core-these-boards-are-no-longer-being-watched = These boards are no longer being watched.
core-these-games-are-too-many-for-one = These games are too many for one chapter.
core-third-check = Third check
core-this-account-was-removed-during-sync = This account was removed during sync.
core-this-account-was-saved-by-an-older = This account was saved by an older KChess. Reconnect your account.
core-this-account-was-saved-by-another-kchess = This account was saved by another KChess app. Reconnect your account.
core-this-bulk-pairing-has-no-games-yet = This bulk pairing has no games yet.
core-this-client-may-not-use-the-core = This client may not use the KChess core.
core-this-database-was-written-by-a-newer = This database was written by a newer KChess. Update KChess to open it.
core-this-event-has-too-many-games-for = This event has too many games for one table.
core-this-game-cannot-be-saved = This game cannot be saved.
core-this-game-could-not-be-read = This game could not be read.
core-this-game-is-no-longer-in-progress = This game is no longer in progress.
core-this-game-is-open-on-another-device = This game is open on another device. Reconnect to play it here.
core-this-game-was-continued-elsewhere-open-it = This game was continued elsewhere. Open it again to see the latest moves.
core-this-operation-was-aborted = This operation was aborted
core-this-position-is-winning-try-again = This position is winning; try again.
core-this-profile-was-used-by-a-newer = This profile was used by a newer KChess. Update KChess to open it.
core-this-review-cannot-be-analysed = This review cannot be analysed: { $reason }.
core-this-round-is-no-longer-in-the = This round is no longer in the broadcast.
core-this-saved-data-is-damaged-or-from = This saved data is damaged or from a newer KChess. It has been preserved; restore a backup or update KChess before changing it.
core-this-session-cannot-be-saved = This session cannot be saved.
core-this-session-is-too-large-to-save = This session is too large to save automatically. Export a PGN copy.
core-this-study-is-too-large-to-save = This study is too large to save automatically. Export a PGN copy.
core-this-study-was-changed-in-another-kchess = This study was changed in another KChess window. Reload it to see the latest version.
core-this-tournament-has-no-games-yet = This tournament has no games yet.
core-this-view-preference-is-too-large-to = This view preference is too large to save.
core-those-games-can-no-longer-be-put = Those games can no longer be put back.
core-threefold-repetition = Threefold repetition
core-time-out = Time out
core-time-out-mate-impossible = Time out, but mate was impossible
core-time-ran-out-mate-impossible = Time ran out, but mate was impossible
core-tokens-is-not-an-object = tokens is not an object
core-too-many-broadcast-alerts = Too many broadcast alerts.
core-too-many-broadcast-alerts-remove-one-first = Too many broadcast alerts. Remove one first.
core-too-many-engines-are-registered = Too many engines are registered.
core-too-many-games = Too many games.
core-too-many-joined-tournaments = Too many joined tournaments.
core-too-many-lichess-requests-are-pending-retry = Too many Lichess requests are pending. Retry shortly.
core-too-many-lookups-try-again-in = Too many lookups. Try again in { $seconds } { $unit }.
core-too-many-mistakes-are-saved-to-keep = Too many mistakes are saved to keep more.
core-too-many-notifications-are-kept = Too many notifications are kept.
core-too-many-position-lookups-are-pending-try = Too many position lookups are pending. Try again shortly.
core-too-many-repertoire-lines-are-scheduled = Too many repertoire lines are scheduled.
core-too-many-repertoire-notes-are-saved = Too many repertoire notes are saved.
core-too-many-repertoires-are-scheduled = Too many repertoires are scheduled.
core-too-many-view-preferences-are-saved = Too many view preferences are saved.
core-took-too-long-to-load = { $what } took too long to load.
core-top-player-ran-out-of-time = Top player ran out of time
core-try-the-position-again = Try the position again.
core-turn-voice-input-off-to-delete-its = Turn voice input off to delete its speech model.
core-tv-antichess = Antichess
core-tv-atomic = Atomic
core-tv-best = Top rated
core-tv-blitz = Blitz
core-tv-bot = Bots
core-tv-bullet = Bullet
core-tv-chess960 = Chess960
core-tv-classical = Classical
core-tv-computer = Computer
core-tv-crazyhouse = Crazyhouse
core-tv-horde = Horde
core-tv-king-of-the-hill = King of the Hill
core-tv-racing-kings = Racing Kings
core-tv-rapid = Rapid
core-tv-three-check = Three-check
core-tv-ultra-bullet = UltraBullet
core-unknown-core-method = Unknown core method { $method }.
core-unreadable = unreadable
core-unreadable-tablebase-list-line = Unreadable tablebase list line: { $line }
core-unsupported-stockfish-archive = Unsupported Stockfish archive.
core-unsupported-value = Unsupported value { $other }.
core-use-the-engines-registered-on-your-account = use the engines registered on your account
core-use-up-to-64-valid-chapters = Use up to 64 valid chapters.
core-variant-win = Variant win
core-voice-input-is-closing = Voice input is closing.
core-voice-input-is-in-use-in-another = Voice input is in use in another KChess window.
core-voice-input-isnt-available-in-this-build = Voice input isn't available in this build.
core-voice-input-isnt-listening = Voice input isn't listening.
core-voice-input-isnt-ready = Voice input isn't ready. { $message }
core-voice-model-archive-is-empty = Voice model archive is empty.
core-voice-model-checksum-mismatch-try-downloading-it = Voice model checksum mismatch. Try downloading it again.
core-voice-model-is-unavailable = Voice model is unavailable.
core-voice-model-preparation-stopped-unexpectedly = Voice model preparation stopped unexpectedly.
core-voice-model-preparation-timed-out = Voice model preparation timed out.
core-voice-model-preparation-was-cancelled = Voice model preparation was cancelled.
core-what-is-on = What is on { $square }?
core-where-is-piece = Where is { $piece }?
core-with-reason = { $message } { $reason }
core-withdraw-your-own-challenge-instead = Withdraw your own challenge instead.
core-write-the-pieces-as-each-sides-like = Write the pieces as each side's, like Nd5 vs e6.
core-yes = Yes
core-you-are-playing-as = You are playing { $opponent } as { $side ->
        [white] White
       *[black] Black
    }.
core-you-can-close-this-tab = You can close this browser tab.
core-you-can-close-this-tab-and-continue = You can close this browser tab and continue in KChess.
core-you-lost =
    { $how ->
         [checkmate] You lost by checkmate
         [resignation] You lost by resignation
         [abandonment] You lost by abandonment
         [cheat] You lost by cheat detection
         [variant] You lost by the variant's rules
         [time] You lost on time
        *[none] You lost
    }
core-you-lost-notice = You lost
core-you-ran-out-of-time = You ran out of time
core-you-resigned = You resigned
core-you-were-checkmated = You were checkmated
core-you-won =
    { $how ->
         [checkmate] You won by checkmate
         [resignation] You won by resignation
         [abandonment] You won by abandonment
         [cheat] You won by cheat detection
         [variant] You won by the variant's rules
         [time] You won on time
        *[none] You won
    }
core-you-won-notice = You won
core-your-account-was-not-connected = Your { $service } account was not connected. Return to KChess to try again when you're ready.
core-your-games-cant-be-renamed = Your games can't be renamed.
core-your-games-could-not-be-read-try = Your games could not be read. Try again.
core-your-games-follows-the-games-you-sync = Your games follows the games you sync and play, so it can't be deleted.
core-your-games-follows-the-games-you-sync-2 = Your games follows the games you sync and play.
core-your-games-holds-only-your-own-games = Your games holds only your own games.
core-your-games-names-the-players-as-their = Your games names the players as their accounts do.
core-your-games-stopped-it-is-written-again = Your games stopped. It is written again next time.
core-your-move-notice = Your move.
core-your-studies-are-too-large-to-download = Your studies are too large to download at once.
core-youre-offline-choose-downloaded = You're offline. Choose Downloaded to use puzzles on this device, or reconnect for online puzzles.
