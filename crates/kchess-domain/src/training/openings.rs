//! Opening names: Lichess's CC0 named lines, as the generated table
//! lists them. Each position takes the name of the shortest line reaching it
//! (the first on a tie, like Lichess), and the names form the family tree the openings page browses.

use serde::{Deserialize, Serialize};
use shakmaty::Position;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::js_slice_end;
use crate::variant::Variant;
use crate::{position, rules};

const OPENINGS_JSON: &str = include_str!("../../data/openings.json");
use crate::rules::INITIAL_FEN as START;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OpeningName {
    pub eco: String,
    pub name: String,
}

/// One named line: its ECO code, its name and its UCI moves from the starting position.
struct Line {
    eco: String,
    name: String,
    moves: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct Data {
    lines: Vec<(String, String, String)>,
}

fn lines() -> &'static [Line] {
    static LINES: OnceLock<Vec<Line>> = OnceLock::new();
    LINES.get_or_init(|| {
        let data: Data = crate::embedded::parse("openings", OPENINGS_JSON);
        data.lines
            .into_iter()
            .map(|(eco, name, moves)| Line {
                eco,
                name,
                moves: moves.split(' ').map(str::to_string).collect(),
            })
            .collect()
    })
}

/// The named positions: the index of the line naming each, keyed by the first four FEN fields.
fn table() -> &'static HashMap<String, usize> {
    static TABLE: OnceLock<HashMap<String, usize>> = OnceLock::new();
    TABLE.get_or_init(|| build_table(lines()))
}

/// Each position `all` reaches, with the index of the first of the shortest lines reaching it.
fn build_table(all: &[Line]) -> HashMap<String, usize> {
    let mut table: HashMap<String, usize> = HashMap::new();
    let Some(start) = rules::setup_start(Variant::Standard, START) else {
        return table;
    };
    for (index, line) in all.iter().enumerate() {
        let mut pos = start.clone();
        let played = line.moves.iter().all(|uci| {
            let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
                return false;
            };
            pos.play_unchecked(m);
            true
        });
        if !played {
            continue;
        }
        let key = rules::repetition_key(&rules::make_fen(&pos)).to_string();
        let shorter = table
            .get(&key)
            .is_none_or(|&known| line.moves.len() < all[known].moves.len());
        if shorter {
            table.insert(key, index);
        }
    }
    table
}

/// The pieces' placement and the side to move, hashed: every position of the table has one of
/// these, so a position whose hash is not among them has no name, and needs no FEN to tell.
/// Coarser than the table's key (it leaves out castling and en passant), so it never turns away
/// a named position.
fn placement_hash(pos: &impl Position) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pos.board().hash(&mut hasher);
    pos.turn().hash(&mut hasher);
    hasher.finish()
}

/// The placements of every named position (`placement_hash`).
fn placements() -> &'static std::collections::HashSet<u64> {
    static PLACEMENTS: OnceLock<std::collections::HashSet<u64>> = OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let Some(start) = rules::setup_start(Variant::Standard, START) else {
            return std::collections::HashSet::new();
        };
        let mut placements = std::collections::HashSet::new();
        for line in lines() {
            let mut pos = start.clone();
            placements.insert(placement_hash(&pos));
            for uci in &line.moves {
                let Some(m) = rules::parse_uci(uci).and_then(|u| rules::legal_move(&pos, u)) else {
                    break;
                };
                pos.play_unchecked(m);
            }
            placements.insert(placement_hash(&pos));
        }
        placements
    })
}

/// The name of the opening reached after `ply` moves. As Lichess suggests, step back
/// from the position until a named one is found. Only games under standard rules have names.
pub fn opening_at<S: AsRef<str>>(
    variant: &str,
    fen: &str,
    moves: &[S],
    ply: f64,
) -> Option<OpeningName> {
    if variant != "standard" {
        return None;
    }
    let mut pos = rules::setup_start(Variant::Standard, fen)?;
    let books = table();
    let placements = placements();
    let named = lines();
    // Writing a FEN for every move was most of the lookup: only a position placed as a named one
    // is written and looked up.
    let name_of = |pos: &shakmaty::variant::VariantPosition| {
        if !placements.contains(&placement_hash(pos)) {
            return None;
        }
        books
            .get(rules::repetition_key(&rules::make_fen(pos)))
            .map(|&index| &named[index])
    };
    let end = js_slice_end(moves.len(), ply);
    // Walk forward once, keeping the last named position: the old code built every FEN and
    // repetition key, then scanned backwards for the same answer. SAN and UCI strings were
    // never read here.
    let mut found = name_of(&pos);
    for text in &moves[..end] {
        let Some(m) = rules::parse_uci(text.as_ref()).and_then(|u| rules::legal_move(&pos, u))
        else {
            break;
        };
        pos.play_unchecked(m);
        if let Some(line) = name_of(&pos) {
            found = Some(line);
        }
    }
    found.map(|line| OpeningName {
        eco: line.eco.clone(),
        name: line.name.clone(),
    })
}

/// One entry of the openings tree. A family (`King's Gambit`) holds the families
/// named after it (`King's Gambit Accepted`, labelled `Accepted`) and its variations, which hold
/// their subvariations. An entry no line is named for exactly has no `eco` or `moves`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OpeningNode {
    /// The full name, as `openingAt` gives it.
    pub name: String,
    /// The part of the name below the parent entry.
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eco: Option<String>,
    /// The shortest line with this name, as UCI moves from the starting position.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moves: Option<Vec<String>>,
    pub children: Vec<OpeningNode>,
}

impl OpeningNode {
    fn new(name: String, label: String) -> OpeningNode {
        OpeningNode {
            name,
            label,
            eco: None,
            moves: None,
            children: Vec::new(),
        }
    }
    fn child(&mut self, name: String, label: &str) -> &mut OpeningNode {
        let at = match self.children.iter().position(|child| child.name == name) {
            Some(at) => at,
            None => {
                self.children
                    .push(OpeningNode::new(name, label.to_string()));
                self.children.len() - 1
            }
        };
        &mut self.children[at]
    }
    fn sort(&mut self) {
        self.children
            .sort_by_cached_key(|child| child.label.to_lowercase());
        self.children.iter_mut().for_each(OpeningNode::sort);
    }
}

/// Every named opening by family, alphabetically at each level.
pub fn opening_tree() -> &'static Vec<OpeningNode> {
    static TREE: OnceLock<Vec<OpeningNode>> = OnceLock::new();
    TREE.get_or_init(|| build_opening_tree(lines()))
}

fn build_opening_tree(lines: &[Line]) -> Vec<OpeningNode> {
    let mut families: Vec<OpeningNode> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for line in lines {
        let (family, variations) = match line.name.split_once(": ") {
            Some((family, rest)) => (family, rest.split(", ").collect::<Vec<_>>()),
            None => (line.name.as_str(), Vec::new()),
        };
        let at = *index.entry(family.to_string()).or_insert_with(|| {
            families.push(OpeningNode::new(family.to_string(), family.to_string()));
            families.len() - 1
        });
        let mut node = &mut families[at];
        for (depth, label) in variations.iter().enumerate() {
            let name = format!("{family}: {}", variations[..=depth].join(", "));
            node = node.child(name, label);
        }
        // Several lines may share a name; the shortest is the one the entry opens.
        if node
            .moves
            .as_ref()
            .is_none_or(|known| line.moves.len() < known.len())
        {
            node.eco = Some(line.eco.clone());
            node.moves = Some(line.moves.clone());
        }
    }
    // A family named after another one (`King's Gambit Accepted`) goes under the longest such.
    let names: Vec<String> = families.iter().map(|family| family.name.clone()).collect();
    let parent_of = |name: &str| {
        names
            .iter()
            .filter(|other| {
                name.starts_with(other.as_str()) && name[other.len()..].starts_with(' ')
            })
            .max_by_key(|other| other.len())
            .cloned()
    };
    let parents: Vec<Option<String>> = names.iter().map(|name| parent_of(name)).collect();
    // Longest names first, so a family has its own sub-families before it moves under its parent.
    let mut order: Vec<usize> = (0..families.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(names[i].len()));
    let mut slots: Vec<Option<OpeningNode>> = families.into_iter().map(Some).collect();
    for i in order {
        let Some(parent) = &parents[i] else { continue };
        let Some(mut family) = slots[i].take() else {
            continue;
        };
        family.label = family.name[parent.len() + 1..].to_string();
        if let Some(target) = slots[index[parent]].as_mut() {
            target.children.push(family);
        }
    }
    let mut roots: Vec<OpeningNode> = slots.into_iter().flatten().collect();
    roots.sort_by_cached_key(|root| root.name.to_lowercase());
    roots.iter_mut().for_each(OpeningNode::sort);
    roots
}

/// The longest line with a Wikibooks page title (deeper pages are rare).
const WIKIBOOKS_PLIES: usize = 40;

/// The Wikibooks “Chess Opening Theory” page of a line from the starting position, as Lichess
/// names it: `Chess_Opening_Theory/1._e4/1...e5/2._f4`. None for an empty, illegal or very long line.
pub fn wikibooks_title<S: AsRef<str>>(moves: &[S]) -> Option<String> {
    if moves.is_empty() || moves.len() > WIKIBOOKS_PLIES {
        return None;
    }
    let start = rules::setup_start(Variant::Standard, START)?;
    let (_, line) = position::line(start, moves, false, false);
    if line.len() != moves.len() {
        return None;
    }
    let mut title = String::from("Chess_Opening_Theory");
    for (ply, step) in line.iter().enumerate() {
        let number = ply / 2 + 1;
        let dots = if ply % 2 == 0 { "._" } else { "..." };
        title.push_str(&format!("/{number}{dots}{}", step.san));
    }
    Some(title)
}

/// The positions (FENs) a line from the starting position reaches, the start first. None when a
/// move is illegal.
pub fn line_fens<S: AsRef<str>>(moves: &[S]) -> Option<Vec<String>> {
    let start = rules::setup_start(Variant::Standard, START)?;
    let first = rules::make_fen(&start);
    let (_, line) = position::line(start, moves, false, false);
    if line.len() != moves.len() {
        return None;
    }
    Some(
        std::iter::once(first)
            .chain(line.into_iter().map(|step| step.fen))
            .collect(),
    )
}

/// Widely played openings, by the line that names each: the first the Openings page lists, and
/// the openings the board editor's Set the board offers.
pub const POPULAR: [&str; 12] = [
    "e2e4 c7c5",
    "e2e4 e7e6",
    "e2e4 c7c6",
    "e2e4 e7e5 g1f3 b8c6 f1b5",
    "e2e4 e7e5 g1f3 b8c6 f1c4",
    "e2e4 d7d5",
    "d2d4 d7d5 c2c4",
    "d2d4 d7d5 c2c4 c7c6",
    "d2d4 g8f6 c2c4 g7g6 b1c3",
    "d2d4 g8f6 c2c4 e7e6 b1c3 f8b4",
    "d2d4 d7d5 g1f3 g8f6 c1f4",
    "c2c4",
];

/// The popular openings (`POPULAR`), each as its name and the position (FEN) its line reaches.
pub fn popular_positions() -> Vec<(String, String)> {
    POPULAR
        .iter()
        .filter_map(|line| {
            let moves: Vec<&str> = line.split(' ').collect();
            let name = opening_at("standard", START, &moves, moves.len() as f64)?.name;
            let fen = line_fens(&moves)?.pop()?;
            Some((name, fen))
        })
        .collect()
}

/// The key Lichess names an opening's puzzles by: its family and first variation
/// (the depth of puzzles' `OpeningTags`), without accents or punctuation, spaces as underscores.
/// `King's Gambit Accepted: Kieseritzky Gambit, Long Whip` → `Kings_Gambit_Accepted_Kieseritzky_Gambit`.
pub fn opening_key(name: &str) -> String {
    let (family, rest) = name.split_once(": ").unwrap_or((name, ""));
    let named = match rest
        .split(", ")
        .next()
        .filter(|variation| !variation.is_empty())
    {
        Some(variation) => format!("{family} {variation}"),
        None => family.to_string(),
    };
    let plain: String = named
        .chars()
        .filter_map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => Some('a'),
            'é' | 'è' | 'ê' | 'ë' => Some('e'),
            'í' | 'ì' | 'î' | 'ï' => Some('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => Some('o'),
            'ú' | 'ù' | 'û' | 'ü' => Some('u'),
            'ć' | 'ç' | 'č' => Some('c'),
            'ñ' | 'ń' => Some('n'),
            c if c.is_ascii_alphanumeric() || c == '-' || c == ' ' => Some(c),
            _ => None,
        })
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join("_")
}

/// A move from an opening explorer, as `LookupMove` gives it.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplorerMove {
    pub uci: String,
    #[serde(default)]
    pub white: f64,
    #[serde(default)]
    pub draws: f64,
    #[serde(default)]
    pub black: f64,
}

/// The replies a drill of an opening asks for or plays beyond its named line.
const REPLIES_MAX: usize = 3;
/// The opponent's replies cover this share of the games…
const REPLIES_COVER: f64 = 0.8;
/// …each played in at least this share of them.
const REPLY_SHARE_MIN: f64 = 0.05;

/// The moves an opening drill continues with from a position the explorer knows.
/// The player is expected to play the most played move; the opponent answers with the popular
/// replies (up to three, until they cover most games, none rarer than one game in twenty).
pub fn opening_replies(moves: &[ExplorerMove], yours: bool) -> Vec<String> {
    let games = |entry: &ExplorerMove| entry.white + entry.draws + entry.black;
    let mut played: Vec<&ExplorerMove> = moves.iter().filter(|entry| games(entry) > 0.0).collect();
    // Stable: equally played moves keep the explorer's order.
    played.sort_by(|a, b| games(b).total_cmp(&games(a)));
    let total: f64 = played.iter().map(|entry| games(entry)).sum();
    if yours {
        return played
            .first()
            .map(|entry| entry.uci.clone())
            .into_iter()
            .collect();
    }
    let mut picked = Vec::new();
    let mut covered = 0.0;
    for entry in played {
        let share = games(entry) / total;
        if picked.len() >= REPLIES_MAX
            || (!picked.is_empty() && (covered >= REPLIES_COVER || share < REPLY_SHARE_MIN))
        {
            break;
        }
        covered += share;
        picked.push(entry.uci.clone());
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(nodes: &'a [OpeningNode], label: &str) -> &'a OpeningNode {
        nodes
            .iter()
            .find(|node| node.label == label)
            .unwrap_or_else(|| panic!("{label} is in the tree"))
    }

    fn walk<'a>(nodes: &'a [OpeningNode], into: &mut HashMap<&'a str, &'a OpeningNode>) {
        for node in nodes {
            into.insert(node.name.as_str(), node);
            walk(&node.children, into);
        }
    }

    /// Of several lines with one name, the entry opens the shortest, the first on a tie.
    fn line(eco: &str, name: &str, moves: &str) -> Line {
        Line {
            eco: eco.to_string(),
            name: name.to_string(),
            moves: moves.split(' ').map(str::to_string).collect(),
        }
    }

}
