//! A tree of boxes: finds the few that matter among many without looking at each.

use crate::solid::Bounds;

/// How many items a leaf has at most.
const LEAF: usize = 4;

pub struct Tree {
    /// The box round each half of the items, and each half of that: the children of `i` are at
    /// `2i + 1` and `2i + 2`.
    nodes: Vec<Bounds>,
    items: Vec<u32>,
}

impl Tree {
    pub fn new(boxes: &[Bounds]) -> Tree {
        let leaves = boxes.len().div_ceil(LEAF).next_power_of_two();
        let mut tree = Tree { nodes: vec![Bounds::EMPTY; 2 * leaves - 1], items: (0..boxes.len() as u32).collect() };
        fill(&mut tree.nodes, 0, &mut tree.items, boxes);
        tree
    }

    /// Hands every item to `each`, in no order that means anything, except those in a box that
    /// `into` turns down.
    pub fn visit(&self, mut into: impl FnMut(&Bounds) -> bool, mut each: impl FnMut(u32)) {
        self.walk(0, &self.items, &mut into, &mut each);
    }

    fn walk(&self, i: usize, items: &[u32], into: &mut impl FnMut(&Bounds) -> bool, each: &mut impl FnMut(u32)) {
        if items.is_empty() || !into(&self.nodes[i]) {
            return;
        }
        if 2 * i + 1 >= self.nodes.len() {
            items.iter().for_each(|&item| each(item));
            return;
        }
        let (low, high) = items.split_at(items.len() / 2);
        self.walk(2 * i + 1, low, into, each);
        self.walk(2 * i + 2, high, into, each);
    }
}

/// Halves the items across the longest side of the box round them, down to the leaves.
fn fill(nodes: &mut [Bounds], i: usize, items: &mut [u32], boxes: &[Bounds]) {
    let round = items.iter().fold(Bounds::EMPTY, |b, &item| b.join(&boxes[item as usize]));
    nodes[i] = round;
    if 2 * i + 1 >= nodes.len() {
        return;
    }
    let size = (round.max - round.min).array();
    let axis = (0..3).fold(0, |best, k| if size[k] > size[best] { k } else { best });
    let place = |item: u32| boxes[item as usize].centre().array()[axis];
    let half = items.len() / 2;
    if half > 0 {
        items.select_nth_unstable_by(half, |&p, &q| place(p).total_cmp(&place(q)).then(p.cmp(&q)));
    }
    let (low, high) = items.split_at_mut(half);
    fill(nodes, 2 * i + 1, low, boxes);
    fill(nodes, 2 * i + 2, high, boxes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    #[test]
    fn a_tree_finds_what_looking_at_each_finds() {
        for count in [0, 1, 4, 5, 37, 500] {
            let boxes: Vec<Bounds> = (0..count)
                .map(|i| {
                    let p = v3(f64::from(i * 37 % 101), f64::from(i * 53 % 89), f64::from(i % 3));
                    Bounds { min: p, max: p + v3(2.0, f64::from(i % 7), 0.0) }
                })
                .collect();
            let tree = Tree::new(&boxes);
            for (i, wanted) in boxes.iter().enumerate() {
                let touches = |b: &Bounds| b.touches(wanted, 0.0);
                let mut found = Vec::new();
                tree.visit(touches, |k| found.extend(touches(&boxes[k as usize]).then_some(k)));
                found.sort_unstable();
                let each: Vec<u32> = (0..count as u32).filter(|&k| touches(&boxes[k as usize])).collect();
                assert_eq!(found, each, "box {i} of {count}");
            }
        }
    }
}
