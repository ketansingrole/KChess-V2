pub fn analysis_context<S: AsRef<str>>(root_fen: &str, moves: &[S]) -> String {
    let moves: Vec<&str> = moves.iter().map(AsRef::as_ref).collect();
    format!("{root_fen}|{}", moves.join(" "))
}
