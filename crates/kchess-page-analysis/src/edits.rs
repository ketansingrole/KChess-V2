use std::collections::VecDeque;

use crate::game::tree::TreeNode;

const UNDO_STEPS_KEPT: usize = 200;

#[derive(Clone)]
pub(super) struct Snapshot {
    pub root: TreeNode,
    pub path: String,
}

pub(super) struct Edits {
    undo: VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    current: Snapshot,
    typing: Option<String>,
}

impl Edits {
    pub(crate) fn new(root: &TreeNode, path: &str) -> Edits {
        Edits {
            undo: VecDeque::new(),
            redo: Vec::new(),
            current: Snapshot {
                root: root.clone(),
                path: path.to_string(),
            },
            typing: None,
        }
    }

    pub(crate) fn reset(&mut self, root: &TreeNode, path: &str) {
        *self = Edits::new(root, path);
    }

    pub(crate) fn track(&mut self, root: &TreeNode, path: &str, typing: Option<String>) {
        if *root == self.current.root {
            self.current.path = path.to_string();
            if typing.is_none() {
                self.typing = None;
            }
            return;
        }
        let joined = typing.is_some() && typing == self.typing;
        if !joined {
            self.undo.push_back(self.current.clone());
            if self.undo.len() > UNDO_STEPS_KEPT {
                self.undo.pop_front();
            }
        }
        self.redo.clear();
        self.current = Snapshot {
            root: root.clone(),
            path: path.to_string(),
        };
        self.typing = typing;
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(crate) fn undo(&mut self) -> Option<Snapshot> {
        let previous = self.undo.pop_back()?;
        self.redo
            .push(std::mem::replace(&mut self.current, previous.clone()));
        self.typing = None;
        Some(previous)
    }

    pub(crate) fn redo(&mut self) -> Option<Snapshot> {
        let next = self.redo.pop()?;
        self.undo
            .push_back(std::mem::replace(&mut self.current, next.clone()));
        self.typing = None;
        Some(next)
    }
}
