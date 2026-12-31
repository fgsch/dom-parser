// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

use super::{ElementRef, NodeData, NodeId, NodeRef};
use crate::selectors::MatchMap;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy)]
pub(crate) enum Position {
    Child,
    LastChild,
    OfType,
    LastOfType,
}

// The tree is immutable after parsing. Readers can independently discover
// and publish the same answer; no slot depends on the visibility of another.
#[derive(Debug, Default)]
pub(super) struct SiblingCache {
    ranks: [AtomicUsize; 4],
    neighbors: [AtomicUsize; 2],
}

impl Clone for SiblingCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl NodeRef<'_> {
    pub(super) fn element_sibling(self, forward: bool) -> Option<Self> {
        let NodeData::Element(element) = &self.node().data else {
            return self.find_element_sibling(forward);
        };
        // Zero means unknown. A self-link marks an edge since an element
        // can never be its own sibling.
        let slot = &element.siblings.neighbors[usize::from(forward)];
        if let Some(id) = NonZeroUsize::new(slot.load(Ordering::Relaxed)) {
            let id = NodeId(id);
            return (id != self.id).then(|| self.wrap(id));
        }
        let sibling = self.find_element_sibling(forward);
        slot.store(sibling.unwrap_or(self).id.0.get(), Ordering::Relaxed);
        sibling
    }
}

impl Position {
    const SCAN_LIMIT: usize = 8;

    fn slot(self, element: ElementRef<'_>) -> &AtomicUsize {
        &element.element().siblings.ranks[self as usize]
    }

    pub(crate) fn get(self, node: NodeRef<'_>) -> Option<usize> {
        self.lookup(node, false)
    }

    pub(crate) fn is_first(self, node: NodeRef<'_>) -> bool {
        // A boundary needs only the nearest element, even across a long
        // comment gap. Computing a rank could visit the entire list.
        let forward = match self {
            Self::Child => false,
            Self::LastChild => true,
            Self::OfType | Self::LastOfType => return self.lookup(node, true) == Some(1),
        };
        node.parent().is_some() && node.element_sibling(forward).is_none()
    }

    fn lookup(self, node: NodeRef<'_>, first_only: bool) -> Option<usize> {
        let element = node.as_element()?;
        let slot = self.slot(element);
        let cached = slot.load(Ordering::Relaxed);
        if cached != 0 {
            return Some(cached);
        }
        let parent = node.parent()?;

        // Bound the walk in raw nodes: one gap may contain thousands of comments.
        let reverse = matches!(self, Self::LastChild | Self::LastOfType);
        let of_type = matches!(self, Self::OfType | Self::LastOfType);
        let mut current = node;
        let mut rank = 1;
        for _ in 0..Self::SCAN_LIMIT {
            let sibling = if reverse {
                current.node().next_sibling
            } else {
                current.node().previous_sibling
            };
            let Some(id) = sibling else {
                slot.store(rank, Ordering::Relaxed);
                return Some(rank);
            };
            current = node.wrap(id);
            if let Some(other) = current.as_element()
                && (!of_type || same_type(element, other))
            {
                // A single peer disproves rank one without counting the rest.
                if first_only {
                    return None;
                }
                let previous = self.slot(other).load(Ordering::Relaxed);
                if previous != 0 {
                    slot.store(rank + previous, Ordering::Relaxed);
                    return Some(rank + previous);
                }
                rank += 1;
            }
        }

        self.populate(parent, node);
        Some(slot.load(Ordering::Relaxed))
    }

    fn populate(self, parent: NodeRef<'_>, target: NodeRef<'_>) {
        let reverse = matches!(self, Self::LastChild | Self::LastOfType);
        let first = if reverse {
            parent.node().last_child
        } else {
            parent.node().first_child
        };
        let siblings = std::iter::successors(first.map(|id| parent.wrap(id)), |sibling| {
            let id = if reverse {
                sibling.node().previous_sibling?
            } else {
                sibling.node().next_sibling?
            };
            Some(parent.wrap(id))
        });
        let mut counts = matches!(self, Self::OfType | Self::LastOfType).then(|| {
            // Each rank of one identifies a distinct type in the cached prefix.
            // Grow with that prefix instead of regrowing the map from zero or
            // reserving a bucket for every sibling in a homogeneous list.
            let known_types = siblings
                .clone()
                .filter_map(NodeRef::as_element)
                .map(|element| self.slot(element).load(Ordering::Relaxed))
                .take_while(|&rank| rank != 0)
                .filter(|&rank| rank == 1)
                .count();
            MatchMap::with_capacity_and_hasher(2 * known_types, Default::default())
        });
        let mut position = 0;
        let mut limit = usize::MAX;
        let mut extending = false;
        for (index, sibling) in siblings.enumerate() {
            let visited = index + 1;
            if let Some(element) = sibling.as_element() {
                position += 1;
                let slot = self.slot(element);
                if position == 1 {
                    extending = slot.load(Ordering::Relaxed) != 0;
                }
                let rank = if let Some(counts) = &mut counts {
                    let name = element.name();
                    let count = counts.entry((&name.ns, &name.local)).or_insert(0);
                    *count += 1;
                    *count
                } else {
                    position
                };
                slot.store(rank, Ordering::Relaxed);
            }

            // Only scan to the first target. Later misses grow the covered
            // prefix geometrically, including any intervening non-elements.
            if sibling == target {
                limit = if extending { 2 * visited } else { visited };
            }
            if visited == limit {
                break;
            }
        }
    }
}

fn same_type(left: ElementRef<'_>, right: ElementRef<'_>) -> bool {
    let left = left.name();
    let right = right.name();
    left.ns == right.ns && left.local == right.local
}
