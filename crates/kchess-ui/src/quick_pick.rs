#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    All,
    Commands,
    Players,
    Settings,
    Help,
}

pub fn parse(raw: &str) -> (Mode, &str) {
    let mode = match raw.chars().next() {
        Some('>') => Mode::Commands,
        Some('@') => Mode::Players,
        Some('#') => Mode::Settings,
        Some('?') => Mode::Help,
        _ => return (Mode::All, raw.trim()),
    };
    (mode, raw[1..].trim())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub score: f64,
    pub ranges: Vec<(usize, usize)>,
}

fn is_break(c: char) -> bool {
    c.is_whitespace() || "·›/@:,()+-".contains(c)
}

fn is_word_start(text: &[char], index: usize) -> bool {
    index == 0 || is_break(text[index - 1])
}

fn find(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&at| haystack[at..at + needle.len()] == *needle)
}

fn match_token(token: &[char], text: &str) -> Option<Match> {
    let original: Vec<char> = text.chars().collect();
    let lower: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    if lower.len() != original.len() {
        return None;
    }
    let mut fallback = None;
    let mut at = find(&lower, token, 0);
    while let Some(index) = at {
        if is_word_start(&original, index) {
            return Some(Match {
                score: 100. + token.len() as f64 * 4. + if index == 0 { 40. } else { 0. },
                ranges: vec![(index, index + token.len() - 1)],
            });
        }
        fallback.get_or_insert(index);
        at = find(&lower, token, index + 1);
    }
    if let Some(index) = fallback
        && token.len() > 1
    {
        return Some(Match {
            score: 50. + token.len() as f64 * 2.,
            ranges: vec![(index, index + token.len() - 1)],
        });
    }
    word_start_subsequence(token, &original, &lower)
}

fn word_start_subsequence(token: &[char], original: &[char], lower: &[char]) -> Option<Match> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut score = 20.;
    let mut from = 0;
    for &c in token {
        let word = (from..lower.len()).find(|&i| lower[i] == c && is_word_start(original, i));
        let next = (from..lower.len()).find(|&i| lower[i] == c);
        let contiguous = !ranges.is_empty() && next == Some(from);
        let at = if contiguous || word.is_none() {
            next
        } else {
            word
        }?;
        if ranges.is_empty() && !is_word_start(original, at) {
            return None;
        }
        match ranges.last_mut() {
            Some(last) if last.1 + 1 == at => {
                last.1 = at;
                score += 6.;
            }
            _ => {
                ranges.push((at, at));
                if is_word_start(original, at) {
                    score += 8.;
                }
            }
        }
        from = at + 1;
    }
    Some(Match { score, ranges })
}

fn merge(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_by_key(|range| range.0);
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.0 <= last.1 + 1 => last.1 = last.1.max(range.1),
            _ => merged.push(range),
        }
    }
    merged
}

const EXACT_LABEL_BONUS: f64 = 100.;

pub fn match_query(query: &str, label: &str, extra: &str) -> Option<Match> {
    let tokens: Vec<Vec<char>> = query
        .to_lowercase()
        .split_whitespace()
        .map(|token| token.chars().collect())
        .collect();
    if tokens.is_empty() {
        return Some(Match {
            score: 0.,
            ranges: Vec::new(),
        });
    }
    let mut score = 0.;
    let mut ranges = Vec::new();
    for token in &tokens {
        if let Some(found) = match_token(token, label) {
            score += found.score;
            ranges.extend(found.ranges);
            continue;
        }
        let found = match_token(token, extra)?;
        score += found.score / 2.;
    }
    if query.trim().to_lowercase() == label.to_lowercase() {
        score += EXACT_LABEL_BONUS;
    }
    Some(Match {
        score,
        ranges: merge(ranges),
    })
}

pub(crate) fn byte_ranges(text: &str, ranges: &[(usize, usize)]) -> Vec<std::ops::Range<usize>> {
    let starts: Vec<usize> = text
        .char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect();
    ranges
        .iter()
        .filter(|(start, end)| start <= end && end + 1 < starts.len())
        .map(|&(start, end)| starts[start]..starts[end + 1])
        .collect()
}

pub fn found(text: &str, words: &[&str], fold: impl Fn(char) -> char) -> Vec<(usize, usize)> {
    let folded: Vec<char> = text.chars().map(&fold).collect();
    let mut ranges = Vec::new();
    for word in words {
        let word: Vec<char> = word.chars().collect();
        let mut from = 0;
        while let Some(at) = find(&folded, &word, from) {
            ranges.push((at, at + word.len() - 1));
            from = at + word.len();
        }
    }
    merge(ranges)
}

pub fn lower(c: char) -> char {
    let mut lowered = c.to_lowercase();
    match (lowered.next(), lowered.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

pub fn push_recent(recent: &[String], id: &str, limit: usize) -> Vec<String> {
    std::iter::once(id.to_string())
        .chain(recent.iter().filter(|entry| *entry != id).cloned())
        .take(limit)
        .collect()
}
