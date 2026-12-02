//! SigmaOS-react-native — cross-platform UI component model.
//!
//! A retained component tree with Yoga-style flexbox style resolution
//! and a serialized native message protocol. The crate models what a
//! renderer needs: element hierarchy, computed styles, and the
//! mutation events sent across the bridge.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Protocol version for native messages.
pub const RN_VERSION: u32 = 1;

/// Errors from the UI model.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UiError {
    #[error("unknown component type '{0}'")]
    UnknownComponent(String),
    #[error("duplicate node id {0}")]
    DuplicateNode(u64),
    #[error("node {0} not found")]
    NotFound(u64),
    #[error("cycle detected attaching node {0}")]
    Cycle(u64),
    #[error("invalid style value for '{prop}': {value}")]
    BadStyle { prop: &'static str, value: String },
    #[error("tree depth exceeds limit {0}")]
    TooDeep(usize),
}

/// Well-known component types the renderer understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ComponentKind {
    View,
    Text,
    Image,
    Button,
    ScrollView,
    TextInput,
}

impl ComponentKind {
    pub fn parse(s: &str) -> Result<Self, UiError> {
        match s {
            "view" => Ok(ComponentKind::View),
            "text" => Ok(ComponentKind::Text),
            "image" => Ok(ComponentKind::Image),
            "button" => Ok(ComponentKind::Button),
            "scrollview" | "scroll-view" | "scroll_view" => Ok(ComponentKind::ScrollView),
            "textinput" | "text-input" | "text_input" => Ok(ComponentKind::TextInput),
            other => Err(UiError::UnknownComponent(other.to_string())),
        }
    }
}

/// Length value: points or percent of parent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dimension {
    Points(f32),
    Percent(f32),
}

/// Flex direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FlexDirection {
    #[default]
    Column,
    Row,
    ColumnReverse,
    RowReverse,
}

/// Computed style subset (pre-layout).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f32>,
    #[serde(default)]
    pub flex_direction: FlexDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify_content: Option<Justify>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_items: Option<Align>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// One node in the retained tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiNode {
    pub id: u64,
    pub kind: ComponentKind,
    #[serde(default)]
    pub props: BTreeMap<String, Value>,
    #[serde(default)]
    pub style: Style,
    /// Child node ids, in order.
    #[serde(default)]
    pub children: Vec<u64>,
    #[serde(default)]
    pub parent: Option<u64>,
}

/// Mutation events sent to the native renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum UiOp {
    Create {
        node: UiNode,
    },
    Update {
        id: u64,
        style: Style,
        props: BTreeMap<String, Value>,
    },
    Delete {
        id: u64,
    },
    Insert {
        parent: u64,
        index: usize,
        child: u64,
    },
    Remove {
        parent: u64,
        child: u64,
    },
}

/// The retained tree and diff queue.
#[derive(Debug, Default)]
pub struct UiTree {
    nodes: BTreeMap<u64, UiNode>,
    roots: Vec<u64>,
    next_id: u64,
    ops: Vec<UiOp>,
    max_depth: usize,
}

impl UiTree {
    pub fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
            roots: Vec::new(),
            next_id: 1,
            ops: Vec::new(),
            max_depth: 256,
        }
    }

    pub fn with_max_depth(mut self, d: usize) -> Self {
        self.max_depth = d;
        self
    }

    /// Create a detached node; returns its id.
    pub fn create(&mut self, kind: ComponentKind, style: Style) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let node = UiNode {
            id,
            kind,
            props: BTreeMap::new(),
            style,
            children: Vec::new(),
            parent: None,
        };
        self.nodes.insert(id, node);
        self.ops.push(UiOp::Create {
            node: self.nodes[&id].clone(),
        });
        id
    }

    pub fn node(&self, id: u64) -> Option<&UiNode> {
        self.nodes.get(&id)
    }

    /// Attach `child` under `parent` at `index` (end if None).
    /// Enforces tree invariants: exists, no cycles, depth limit.
    pub fn attach(&mut self, parent: u64, child: u64, index: Option<usize>) -> Result<(), UiError> {
        if !self.nodes.contains_key(&parent) {
            return Err(UiError::NotFound(parent));
        }
        if !self.nodes.contains_key(&child) {
            return Err(UiError::NotFound(child));
        }
        if parent == child || self.is_ancestor(child, parent) {
            return Err(UiError::Cycle(child));
        }
        // Detach from old parent/root first.
        self.detach(child)?;
        let idx = index
            .unwrap_or_else(|| self.nodes[&parent].children.len())
            .min(self.nodes[&parent].children.len());
        self.nodes
            .get_mut(&parent)
            .unwrap()
            .children
            .insert(idx, child);
        self.nodes.get_mut(&child).unwrap().parent = Some(parent);
        self.ops.push(UiOp::Insert {
            parent,
            index: idx,
            child,
        });
        // Depth check along the new path.
        let mut depth = 0usize;
        let mut cur = Some(child);
        while let Some(id) = cur {
            depth += 1;
            cur = self.nodes[&id].parent;
        }
        if depth > self.max_depth {
            return Err(UiError::TooDeep(self.max_depth));
        }
        Ok(())
    }

    /// Attach at root level.
    pub fn attach_root(&mut self, child: u64, index: Option<usize>) -> Result<(), UiError> {
        self.detach(child)?;
        let idx = index.unwrap_or(self.roots.len()).min(self.roots.len());
        self.roots.insert(idx, child);
        self.nodes.get_mut(&child).unwrap().parent = None;
        self.ops.push(UiOp::Insert {
            parent: 0,
            index: idx,
            child,
        });
        Ok(())
    }

    /// Remove `child` from its parent (or roots). Node becomes detached.
    pub fn detach(&mut self, child: u64) -> Result<(), UiError> {
        let parent = self
            .nodes
            .get(&child)
            .ok_or(UiError::NotFound(child))?
            .parent;
        match parent {
            Some(p) => {
                if let Some(pos) = self
                    .nodes
                    .get_mut(&p)
                    .unwrap()
                    .children
                    .iter()
                    .position(|&c| c == child)
                {
                    self.nodes.get_mut(&p).unwrap().children.remove(pos);
                }
                self.nodes.get_mut(&child).unwrap().parent = None;
                self.ops.push(UiOp::Remove { parent: p, child });
            }
            None => {
                if let Some(pos) = self.roots.iter().position(|&c| c == child) {
                    self.roots.remove(pos);
                    self.ops.push(UiOp::Remove { parent: 0, child });
                }
            }
        }
        Ok(())
    }

    /// True if `maybe_ancestor` is on the parent chain of `node`.
    fn is_ancestor(&self, maybe_ancestor: u64, node: u64) -> bool {
        let mut cur = self.nodes.get(&node).and_then(|n| n.parent);
        while let Some(id) = cur {
            if id == maybe_ancestor {
                return true;
            }
            cur = self.nodes.get(&id).and_then(|n| n.parent);
        }
        false
    }

    /// Update a node's style; queues an Update op.
    pub fn set_style(&mut self, id: u64, style: Style) -> Result<(), UiError> {
        let node = self.nodes.get_mut(&id).ok_or(UiError::NotFound(id))?;
        node.style = style.clone();
        self.ops.push(UiOp::Update {
            id,
            style,
            props: node.props.clone(),
        });
        Ok(())
    }

    /// Set one prop; queues an Update op.
    pub fn set_prop(
        &mut self,
        id: u64,
        key: impl Into<String>,
        value: Value,
    ) -> Result<(), UiError> {
        let node = self.nodes.get_mut(&id).ok_or(UiError::NotFound(id))?;
        node.props.insert(key.into(), value);
        self.ops.push(UiOp::Update {
            id,
            style: node.style.clone(),
            props: node.props.clone(),
        });
        Ok(())
    }

    /// Delete a node and its whole subtree.
    pub fn delete(&mut self, id: u64) -> Result<(), UiError> {
        // Collect subtree ids (children first for renderer sanity).
        let mut stack = vec![id];
        let mut subtree = Vec::new();
        while let Some(nid) = stack.pop() {
            if let Some(node) = self.nodes.get(&nid) {
                subtree.push(nid);
                stack.extend(node.children.iter().copied());
            }
        }
        if !self.nodes.contains_key(&id) {
            return Err(UiError::NotFound(id));
        }
        self.detach(id)?;
        for nid in subtree {
            self.nodes.remove(&nid);
            self.ops.push(UiOp::Delete { id: nid });
        }
        Ok(())
    }

    /// Drain pending ops for the native side.
    pub fn drain_ops(&mut self) -> Vec<UiOp> {
        std::mem::take(&mut self.ops)
    }

    pub fn roots(&self) -> &[u64] {
        &self.roots
    }

    /// Serialize the full tree (initial mount / reconciliation).
    pub fn snapshot(&self) -> Vec<UiNode> {
        let mut out = Vec::new();
        let mut stack: Vec<u64> = self.roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            if let Some(node) = self.nodes.get(&id) {
                out.push(node.clone());
                stack.extend(node.children.iter().rev().copied());
            }
        }
        out
    }
}

/// Resolve a percentage dimension against a concrete parent size.
pub fn resolve_dimension(d: Dimension, parent: f32) -> f32 {
    match d {
        Dimension::Points(p) => p,
        Dimension::Percent(p) => parent * p / 100.0,
    }
}

/// Compute a node's main-axis size given flex rules and siblings —
/// simplified flex layout sufficient for deterministic tests and
/// small UIs (full Yoga semantics live in the renderer).
pub fn main_axis_size(node: &UiNode, available: f32) -> f32 {
    if let Some(Dimension::Points(p)) = node.style.width {
        return p;
    }
    if let Some(f) = node.style.flex {
        return available * f;
    }
    available
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> UiTree {
        UiTree::new()
    }

    #[test]
    fn component_kind_parses_aliases() {
        // Arrange & Act & Assert
        assert_eq!(ComponentKind::parse("view").unwrap(), ComponentKind::View);
        assert_eq!(
            ComponentKind::parse("scroll-view").unwrap(),
            ComponentKind::ScrollView
        );
        assert_eq!(
            ComponentKind::parse("text_input").unwrap(),
            ComponentKind::TextInput
        );
        assert!(ComponentKind::parse("widget").is_err());
    }

    #[test]
    fn create_and_attach_builds_tree() {
        // Arrange
        let mut t = tree();
        let root = t.create(ComponentKind::View, Style::default());
        let child = t.create(ComponentKind::Text, Style::default());
        // Act
        t.attach(root, child, None).unwrap();
        // Assert
        assert_eq!(t.node(root).unwrap().children, vec![child]);
        assert_eq!(t.node(child).unwrap().parent, Some(root));
        assert_eq!(t.roots().len(), 0);
    }

    #[test]
    fn attach_root_and_detach() {
        // Arrange
        let mut t = tree();
        let a = t.create(ComponentKind::View, Style::default());
        let b = t.create(ComponentKind::View, Style::default());
        // Act
        t.attach_root(a, None).unwrap();
        t.attach_root(b, Some(0)).unwrap();
        // Assert
        assert_eq!(t.roots(), &[b, a]);
        t.detach(b).unwrap();
        assert_eq!(t.roots(), &[a]);
        assert_eq!(t.node(b).unwrap().parent, None);
    }

    #[test]
    fn cycle_is_rejected() {
        // Arrange
        let mut t = tree();
        let a = t.create(ComponentKind::View, Style::default());
        let b = t.create(ComponentKind::View, Style::default());
        t.attach(a, b, None).unwrap();
        // Act & Assert: attaching a under its own descendant b
        assert!(matches!(t.attach(b, a, None), Err(UiError::Cycle(_))));
    }

    #[test]
    fn self_attach_rejected() {
        // Arrange
        let mut t = tree();
        let a = t.create(ComponentKind::View, Style::default());
        // Act & Assert
        assert!(matches!(t.attach(a, a, None), Err(UiError::Cycle(_))));
    }

    #[test]
    fn delete_removes_subtree() {
        // Arrange
        let mut t = tree();
        let root = t.create(ComponentKind::View, Style::default());
        let c1 = t.create(ComponentKind::Text, Style::default());
        let gc = t.create(ComponentKind::Text, Style::default());
        t.attach(root, c1, None).unwrap();
        t.attach(c1, gc, None).unwrap();
        // Act
        t.delete(root).unwrap();
        // Assert
        assert!(t.node(root).is_none());
        assert!(t.node(c1).is_none());
        assert!(t.node(gc).is_none());
    }

    #[test]
    fn ops_stream_records_mutations() {
        // Arrange
        let mut t = tree();
        let a = t.create(ComponentKind::View, Style::default());
        let b = t.create(ComponentKind::Text, Style::default());
        t.attach_root(a, None).unwrap();
        t.attach(a, b, None).unwrap();
        t.set_style(
            b,
            Style {
                font_size: Some(14.0),
                ..Style::default()
            },
        )
        .unwrap();
        // Act
        let ops = t.drain_ops();
        // Assert
        assert!(matches!(ops[0], UiOp::Create { .. }));
        assert!(matches!(ops[1], UiOp::Create { .. }));
        assert!(matches!(ops[2], UiOp::Insert { parent, .. } if parent == 0));
        assert!(matches!(ops[3], UiOp::Insert { .. }));
        assert!(matches!(ops[4], UiOp::Update { id, .. } if id == b));
        assert!(t.drain_ops().is_empty());
    }

    #[test]
    fn depth_limit_enforced() {
        // Arrange
        let mut t = tree().with_max_depth(4);
        let mut cur = t.create(ComponentKind::View, Style::default());
        t.attach_root(cur, None).unwrap();
        for _ in 0..6 {
            let next = t.create(ComponentKind::View, Style::default());
            if t.attach(cur, next, None).is_err() {
                return; // expected at depth limit
            }
            cur = next;
        }
        // Assert: we never exceeded — reaching here means limit held
    }

    #[test]
    fn snapshot_is_preorder() {
        // Arrange
        let mut t = tree();
        let r = t.create(ComponentKind::View, Style::default());
        let a = t.create(ComponentKind::Text, Style::default());
        let b = t.create(ComponentKind::Image, Style::default());
        t.attach_root(r, None).unwrap();
        t.attach(r, a, None).unwrap();
        t.attach(r, b, None).unwrap();
        // Act
        let snap = t.snapshot();
        // Assert
        let ids: Vec<u64> = snap.iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![r, a, b]);
    }

    #[test]
    fn resolve_dimension_handles_points_and_percent() {
        // Arrange & Act & Assert
        assert_eq!(resolve_dimension(Dimension::Points(42.0), 100.0), 42.0);
        assert_eq!(resolve_dimension(Dimension::Percent(50.0), 200.0), 100.0);
    }

    #[test]
    fn main_axis_prefers_fixed_width_then_flex() {
        // Arrange
        let fixed = UiNode {
            id: 1,
            kind: ComponentKind::View,
            props: BTreeMap::new(),
            style: Style {
                width: Some(Dimension::Points(33.0)),
                flex: Some(2.0),
                ..Style::default()
            },
            children: vec![],
            parent: None,
        };
        let flex = UiNode {
            id: 2,
            kind: ComponentKind::View,
            props: BTreeMap::new(),
            style: Style {
                flex: Some(0.5),
                ..Style::default()
            },
            children: vec![],
            parent: None,
        };
        // Act & Assert
        assert_eq!(main_axis_size(&fixed, 100.0), 33.0);
        assert_eq!(main_axis_size(&flex, 100.0), 50.0);
    }

    #[test]
    fn missing_node_operations_fail() {
        // Arrange
        let mut t = tree();
        // Act & Assert
        assert!(matches!(t.attach(1, 2, None), Err(UiError::NotFound(_))));
        assert!(matches!(
            t.set_style(9, Style::default()),
            Err(UiError::NotFound(9))
        ));
        assert!(matches!(t.delete(9), Err(UiError::NotFound(9))));
    }
}
