//! The solver's graph: nodes and directed edges, each through a direction's table.

use super::{BuildError, Dir, Node};

/// An edge out of a node: `to` must stay inside what the node allows through table `dir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub to: Node,
    pub dir: Dir,
}

/// Directed edges, kept by source (CSR), each source's sorted by (dir, to). Never assumes
/// symmetry: whoever builds it adds the opposite edge if it wants one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    nodes: u32,
    dirs: u8,
    start: Vec<u32>,
    edges: Vec<Edge>,
}

impl Graph {
    pub fn builder(nodes: u32, dirs: u8) -> GraphBuilder {
        GraphBuilder { nodes, dirs, list: vec![], error: None }
    }

    pub fn nodes(&self) -> u32 {
        self.nodes
    }

    pub fn dirs(&self) -> u8 {
        self.dirs
    }

    /// The edges out of `a`, by (dir, to).
    pub fn out(&self, a: Node) -> &[Edge] {
        &self.edges[self.start[a as usize] as usize..self.start[a as usize + 1] as usize]
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }
}

/// Edges given in any order make the same graph.
pub struct GraphBuilder {
    nodes: u32,
    dirs: u8,
    list: Vec<(Node, Dir, Node)>,
    error: Option<BuildError>,
}

impl GraphBuilder {
    /// The edge `from -> to` through table `dir` (self-loops and parallel edges are fine).
    pub fn edge(&mut self, from: Node, to: Node, dir: Dir) -> &mut Self {
        if from >= self.nodes || to >= self.nodes {
            self.error.get_or_insert(BuildError::Node(from.max(to)));
        } else if dir >= self.dirs {
            self.error.get_or_insert(BuildError::Dir(dir));
        } else {
            self.list.push((from, dir, to));
        }
        self
    }

    pub fn build(&mut self) -> Result<Graph, BuildError> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        let mut list = std::mem::take(&mut self.list);
        list.sort();
        list.dedup();
        let mut start = vec![0u32; self.nodes as usize + 1];
        for &(from, _, _) in &list {
            start[from as usize + 1] += 1;
        }
        for i in 0..self.nodes as usize {
            start[i + 1] += start[i];
        }
        let edges = list.iter().map(|&(_, dir, to)| Edge { to, dir }).collect();
        Ok(Graph { nodes: self.nodes, dirs: self.dirs, start, edges })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_sorted_and_kept_once_whatever_the_order() {
        let a = Graph::builder(3, 2).edge(2, 0, 1).edge(0, 2, 0).edge(0, 1, 1).edge(0, 1, 0).edge(0, 2, 0).edge(1, 1, 0).build().unwrap();
        let b = Graph::builder(3, 2).edge(1, 1, 0).edge(0, 1, 0).edge(0, 2, 0).edge(0, 1, 1).edge(2, 0, 1).build().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.out(0), &[Edge { to: 1, dir: 0 }, Edge { to: 2, dir: 0 }, Edge { to: 1, dir: 1 }]);
        assert_eq!(a.out(1), &[Edge { to: 1, dir: 0 }]);
        assert_eq!((a.edge_count(), a.nodes(), a.dirs()), (5, 3, 2));
        assert_eq!(Graph::builder(3, 2).edge(0, 3, 0).build(), Err(BuildError::Node(3)));
        assert_eq!(Graph::builder(3, 2).edge(0, 1, 2).build(), Err(BuildError::Dir(2)));
        assert_eq!(Graph::builder(0, 0).build().unwrap().edge_count(), 0);
    }
}
