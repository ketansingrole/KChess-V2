use std::collections::BTreeSet;

use serde_json::{Value, json};

pub enum Body {
    Json(u16, Value),
    Lines(Vec<Value>),
}

fn refused(error: &str) -> Body {
    Body::Json(400, json!({ "error": error }))
}

fn ok() -> Body {
    Body::Json(200, json!({ "ok": true }))
}

const PER_PAGE: usize = 6;
const DEDUP_MS: i64 = 10 * 60_000;
const PER_WEEK: usize = 2;
const WEEK_MS: i64 = 7 * 24 * 3_600_000;

#[derive(Clone, Debug)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub open: bool,
    pub password: Option<String>,
    pub leaders: Vec<String>,
    pub members: Vec<(String, i64)>,
    pub requests: Vec<Request>,
    pub public_members: bool,
    pub arenas: Vec<Value>,
    pub swiss: Vec<Value>,
    pub accepts_after: Option<i64>,
}

impl Team {
    pub fn is_member(&self, user: &str) -> bool {
        self.members.iter().any(|(name, _)| name == user)
    }

    pub fn pending(&self, user: &str) -> bool {
        self.requests
            .iter()
            .any(|request| request.user == user && !request.declined)
    }

    fn json(&self, viewer: Option<&str>) -> Value {
        let leaders: Vec<Value> = self.leaders.iter().map(|name| light_user(name)).collect();
        let joined = viewer.is_some_and(|viewer| self.is_member(viewer));
        let requested = viewer.is_some_and(|viewer| {
            !joined && self.requests.iter().any(|request| request.user == viewer)
        });
        json!({
            "id": self.id, "name": self.name, "description": format!("The {} team.", self.name),
            "open": self.open, "leader": light_user(&self.leaders[0]),
            "nbMembers": self.members.len(), "leaders": leaders, "joined": joined,
            "requested": requested,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub user: String,
    pub message: String,
    pub date: i64,
    pub declined: bool,
}

#[derive(Clone, Debug)]
pub struct Update {
    pub id: String,
    pub team: String,
    pub text: String,
    pub sender: String,
    pub date: i64,
    pub seen_by: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Teams {
    pub teams: Vec<Team>,
    pub updates: Vec<Update>,
    asked: Vec<(String, String, i64)>,
}

fn light_user(name: &str) -> Value {
    json!({ "name": name, "id": name.to_lowercase() })
}

fn fields(text: &str) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("https://lichess.test/?{text}"))
        .expect("a form")
        .query_pairs()
        .into_owned()
        .collect()
}

pub fn field(text: &str, key: &str) -> Option<String> {
    fields(text)
        .into_iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

impl Teams {
    pub fn team(&self, id: &str) -> Option<&Team> {
        self.teams.iter().find(|team| team.id == id)
    }

    pub fn tick(&mut self, now: i64) {
        for team in &mut self.teams {
            let Some(after) = team.accepts_after else {
                continue;
            };
            let (due, waiting): (Vec<Request>, Vec<Request>) = std::mem::take(&mut team.requests)
                .into_iter()
                .partition(|request| !request.declined && request.date + after <= now);
            team.requests = waiting;
            for request in due {
                team.members.push((request.user, request.date + after));
            }
        }
    }

    fn team_mut(&mut self, id: &str) -> Option<&mut Team> {
        self.teams.iter_mut().find(|team| team.id == id)
    }

    pub fn routes(path: &str) -> bool {
        path.starts_with("/api/team/") || path.starts_with("/team/")
    }

    pub fn answer(
        &mut self,
        user: Option<&str>,
        method: &str,
        url: &reqwest::Url,
        body: &str,
        now: i64,
        message_id: String,
    ) -> Body {
        let query = url.query().unwrap_or("");
        let parts: Vec<&str> = url.path().trim_start_matches('/').split('/').collect();
        match (method, parts.as_slice()) {
            ("GET", ["api", "team", "of", name]) => {
                let teams: Vec<Value> = self
                    .teams
                    .iter()
                    .filter(|team| {
                        team.members
                            .iter()
                            .any(|(member, _)| member.eq_ignore_ascii_case(name))
                    })
                    .map(|team| team.json(None))
                    .collect();
                Body::Json(200, json!(teams))
            }
            ("GET", ["api", "team", id]) => match self.team(id) {
                Some(team) => Body::Json(200, team.json(user)),
                None => Body::Json(404, json!({ "error": "Not found" })),
            },
            ("GET", ["api", "team", id, "users"]) => {
                let Some(team) = self.team(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !team.public_members && !user.is_some_and(|user| team.is_member(user)) {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                }
                let mut members = team.members.clone();
                members.sort_by_key(|member| std::cmp::Reverse(member.1));
                Body::Lines(
                    members
                        .iter()
                        .map(|(name, at)| {
                            let mut member = light_user(name);
                            member["joinedTeamAt"] = json!(at);
                            member
                        })
                        .collect(),
                )
            }
            ("GET", ["api", "team", id, "arena"]) => match self.team(id) {
                Some(team) => Body::Lines(team.arenas.clone()),
                None => Body::Json(404, json!({ "error": "Not found" })),
            },
            ("GET", ["api", "team", id, "swiss"]) => match self.team(id) {
                Some(team) => Body::Lines(team.swiss.clone()),
                None => Body::Json(404, json!({ "error": "Not found" })),
            },
            ("GET", ["api", "team", id, "requests"]) => {
                let Some(team) = self.team(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !user.is_some_and(|user| team.leaders.iter().any(|leader| leader == user)) {
                    return refused("Insufficient team permissions");
                }
                let requests: Vec<Value> = team
                    .requests
                    .iter()
                    .filter(|request| !request.declined)
                    .map(|request| {
                        json!({
                            "request": { "userId": request.user.to_lowercase(), "teamId": team.id,
                                         "message": request.message, "date": request.date },
                            "user": { "id": request.user.to_lowercase(), "username": request.user,
                                      "perfs": {} },
                        })
                    })
                    .collect();
                Body::Json(200, json!(requests))
            }
            ("POST", ["api", "team", id, "request", player, decision]) => {
                let Some(team) = self.team_mut(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !user.is_some_and(|user| team.leaders.iter().any(|leader| leader == user)) {
                    return refused("Insufficient team permissions");
                }
                let Some(at) = team
                    .requests
                    .iter()
                    .position(|request| request.user.eq_ignore_ascii_case(player))
                else {
                    return refused("No such team join request");
                };
                match *decision {
                    "accept" => {
                        let request = team.requests.remove(at);
                        if !team.is_member(&request.user) {
                            team.members.push((request.user, now));
                        }
                    }
                    "decline" => team.requests[at].declined = true,
                    _ => {}
                }
                ok()
            }
            ("POST", ["api", "team", id, "kick", player]) => {
                let Some(team) = self.team_mut(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !user.is_some_and(|user| team.leaders.iter().any(|leader| leader == user)) {
                    return refused("Insufficient team permissions");
                }
                let kicked = team.members.iter().position(|(name, _)| {
                    name.eq_ignore_ascii_case(player) && !team.leaders.contains(name)
                });
                if let Some(at) = kicked {
                    let (name, _) = team.members.remove(at);
                    team.requests.retain(|request| request.user != name);
                    team.requests.push(Request {
                        user: name,
                        message: "Kicked from team".to_string(),
                        date: now,
                        declined: true,
                    });
                }
                ok()
            }
            ("POST", ["team", id, "join"]) => {
                let Some(user) = user else {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                };
                let Some(team) = self.team_mut(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if team.open {
                    let password = field(body, "password").unwrap_or_default();
                    if team.password.as_deref().unwrap_or("") != password {
                        return refused("This team requires a password.");
                    }
                    if !team.is_member(user) {
                        team.members.push((user.to_string(), now));
                    }
                    return ok();
                }
                let Some(message) = field(body, "message") else {
                    return refused("This team requires confirmation.");
                };
                let asked = team.requests.iter().any(|request| request.user == user);
                if !team.is_member(user) && !asked {
                    team.requests.push(Request {
                        user: user.to_string(),
                        message,
                        date: now,
                        declined: false,
                    });
                }
                ok()
            }
            ("POST", ["team", id, "quit"]) => {
                let Some(user) = user else {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                };
                let Some(team) = self.team_mut(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if team.leaders.iter().all(|leader| leader == user) {
                    return refused("You can't leave the team as the only leader.");
                }
                let pending = team
                    .requests
                    .iter()
                    .position(|request| request.user == user && !request.declined);
                match pending {
                    Some(at) => {
                        team.requests.remove(at);
                    }
                    None => team.members.retain(|(name, _)| name != user),
                }
                ok()
            }
            ("POST", ["team", id, "pm-all"]) => {
                let Some(user) = user else {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                };
                let Some(team) = self.team(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !team.leaders.iter().any(|leader| leader == user) {
                    return Body::Json(303, json!({}));
                }
                let text = field(body, "message")
                    .unwrap_or_default()
                    .replace("\r\n", "\n");
                if text.chars().count() < 3 {
                    return Body::Json(
                        400,
                        json!({ "message": ["Must be at least 3 characters"] }),
                    );
                }
                let team = team.id.clone();
                let again = self
                    .asked
                    .iter()
                    .any(|(to, said, at)| *to == team && *said == text && now - at < DEDUP_MS);
                if again {
                    return Body::Json(
                        400,
                        json!({ "duplicate": ["You already sent this message recently"] }),
                    );
                }
                self.asked.push((team.clone(), text.clone(), now));
                let this_week = self
                    .updates
                    .iter()
                    .filter(|update| update.team == team && now - update.date < WEEK_MS)
                    .count();
                if this_week >= PER_WEEK {
                    return Body::Json(
                        429,
                        json!({ "error": "Too many requests. Try again later." }),
                    );
                }
                self.updates.push(Update {
                    id: message_id,
                    team,
                    text,
                    sender: user.to_string(),
                    date: now,
                    seen_by: BTreeSet::new(),
                });
                ok()
            }
            ("GET", ["team", "updates"]) => {
                let Some(user) = user else {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                };
                let mine: Vec<String> = self
                    .teams
                    .iter()
                    .filter(|team| team.is_member(user))
                    .map(|team| team.id.clone())
                    .collect();
                let page = page_of(query);
                Body::Json(
                    200,
                    json!({ "updates": self.page(user, &mine, page, false), "byTeam": [] }),
                )
            }
            ("GET", ["team", "updates", id]) => {
                let Some(user) = user else {
                    return Body::Json(401, json!({ "error": "Unauthorized" }));
                };
                let Some(team) = self.team(id) else {
                    return Body::Json(404, json!({ "error": "Not found" }));
                };
                if !team.is_member(user) {
                    return Body::Json(303, json!({}));
                }
                let (light_team, page) =
                    (json!({ "id": team.id, "name": team.name }), page_of(query));
                let updates = self.page(user, &[id.to_string()], page, true);
                Body::Json(
                    200,
                    json!({ "team": light_team, "subscribed": true, "updates": updates, "byTeam": [] }),
                )
            }
            _ => Body::Json(404, json!({ "error": "Not found" })),
        }
    }

    fn page(&mut self, user: &str, teams: &[String], page: usize, mark_seen: bool) -> Value {
        let mut all: Vec<usize> = (0..self.updates.len())
            .filter(|at| teams.contains(&self.updates[*at].team))
            .collect();
        all.sort_by(|a, b| {
            let (a, b) = (&self.updates[*a], &self.updates[*b]);
            b.date.cmp(&a.date).then_with(|| b.id.cmp(&a.id))
        });
        let pages = all.len().div_ceil(PER_PAGE).max(1);
        let shown: Vec<usize> = all
            .iter()
            .skip((page - 1) * PER_PAGE)
            .take(PER_PAGE)
            .copied()
            .collect();
        let results: Vec<Value> = shown
            .iter()
            .map(|at| {
                let update = &self.updates[*at];
                let name = self
                    .team(&update.team)
                    .map_or(update.team.clone(), |team| team.name.clone());
                json!({
                    "msg": { "id": update.id, "team": { "id": update.team, "name": name },
                             "text": update.text, "sender": light_user(&update.sender),
                             "date": update.date },
                    "seen": update.seen_by.contains(user),
                })
            })
            .collect();
        if mark_seen {
            for at in shown {
                self.updates[at].seen_by.insert(user.to_string());
            }
        }
        json!({
            "currentPage": page, "maxPerPage": PER_PAGE, "currentPageResults": results,
            "nbResults": all.len(), "previousPage": (page > 1).then(|| page - 1),
            "nextPage": (page < pages).then(|| page + 1), "nbPages": pages,
        })
    }
}

fn page_of(query: &str) -> usize {
    field(query, "page")
        .and_then(|page| page.parse().ok())
        .unwrap_or(1usize)
        .max(1)
}
