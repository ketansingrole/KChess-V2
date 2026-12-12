use serde::{Serialize, Serializer};
use shakmaty::{Board, Color, Role};

pub fn name(role: Role) -> &'static str {
    match role {
        Role::Pawn => "pawn",
        Role::Knight => "knight",
        Role::Bishop => "bishop",
        Role::Rook => "rook",
        Role::Queen => "queen",
        Role::King => "king",
    }
}

pub(crate) fn from_name(name: &str) -> Option<Role> {
    Role::ALL.into_iter().find(|&role| self::name(role) == name)
}

pub(crate) fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 0,
    }
}

pub(crate) fn of(board: &Board, color: Color) -> i32 {
    Role::ALL
        .iter()
        .map(|&role| value(role) * (board.by_color(color) & board.by_role(role)).count() as i32)
        .sum()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Diff {
    #[serde(serialize_with = "names")]
    #[schemars(with = "Vec<String>")]
    pub white: Vec<Role>,
    #[serde(serialize_with = "names")]
    #[schemars(with = "Vec<String>")]
    pub black: Vec<Role>,
    pub score: i64,
}

fn names<S: Serializer>(roles: &[Role], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(roles.iter().map(|&role| name(role)))
}

pub fn diff(fen: &str) -> Diff {
    let mut counts = [[0i64; 6]; 2];
    for c in fen.split(' ').next().unwrap_or("").chars() {
        if let Some(role) = Role::from_char(c.to_ascii_lowercase()) {
            counts[usize::from(c.is_ascii_lowercase())][role as usize - 1] += 1;
        }
    }
    let [white_counts, black_counts] = counts;
    let mut diff = Diff {
        white: Vec::new(),
        black: Vec::new(),
        score: 0,
    };
    for role in Role::ALL.into_iter().rev() {
        let (ours, theirs) = (
            white_counts[role as usize - 1],
            black_counts[role as usize - 1],
        );
        let (side, extra) = if ours > theirs {
            (&mut diff.white, ours - theirs)
        } else {
            (&mut diff.black, theirs - ours)
        };
        side.extend(std::iter::repeat_n(role, extra as usize));
        diff.score += (ours - theirs) * i64::from(value(role));
    }
    diff
}
