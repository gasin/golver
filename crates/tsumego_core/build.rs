//! Precompute at-most-one-eye (X) and live (L2) pockets of at most six intersections.
//! Select shapes that pass the central-board read both with and without
//! outside dame. The resulting key only needs internal adjacency.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

type Shape = Vec<(i8, i8)>;
type Graph = [u8; 6];

fn grow(shapes: BTreeSet<Shape>) -> BTreeSet<Shape> {
    let mut next = BTreeSet::new();
    for shape in shapes {
        for &(y, x) in &shape {
            for p in [(y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)] {
                if !shape.contains(&p) {
                    let mut expanded = shape.clone();
                    expanded.push(p);
                    expanded.sort_unstable();
                    let (top, left) = expanded[0];
                    next.insert(expanded.iter().map(|(r, c)| (r - top, c - left)).collect());
                }
            }
        }
    }
    next
}

fn graph(shape: &Shape) -> Graph {
    let mut edges = [0; 6];
    for (i, &(y, x)) in shape.iter().enumerate() {
        for (j, &(r, c)) in shape.iter().enumerate() {
            if y.abs_diff(r) + x.abs_diff(c) == 1 {
                edges[i] |= 1 << j;
            }
        }
    }
    edges
}

fn points(mut bits: u8) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if bits == 0 {
            return None;
        }
        let i = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        Some(i)
    })
}

fn adjacent(edges: &Graph, bits: u8) -> u8 {
    points(bits).fold(0, |result, i| result | edges[i])
}

fn reach(edges: &Graph, mut seed: u8, area: u8) -> u8 {
    loop {
        let more = adjacent(edges, seed) & area & !seed;
        if more == 0 {
            return seed;
        }
        seed |= more;
    }
}

// All defenses must join the target. A split, even a potentially harmless
// one, leaves this sufficient condition undecided.
fn defense(g: &Graph, area: u8, stones: u8, border: u8, dame: bool) -> bool {
    let empty = area & !stones;
    if empty & !border != 0 {
        return false;
    }
    for q in points(empty) {
        let rest = area ^ (1 << q);
        if rest == 0 {
            continue;
        }
        if reach(g, rest & rest.wrapping_neg(), rest) != rest {
            return false;
        }
        let air = adjacent(g, rest & !stones);
        let surviving = reach(g, stones & air, stones);
        if !attack(g, rest, surviving, border | g[q], dame) {
            return false;
        }
    }
    // Repeated passes allow the attacker to exhaust the outside dame.
    attack(g, area, stones, border, false)
}

fn attack(g: &Graph, area: u8, stones: u8, border: u8, dame: bool) -> bool {
    let empty = area & !stones;
    if empty.is_power_of_two() {
        // With outside dame, filling the last point could be suicide.
        return !dame || defense(g, area, stones, border, true);
    }
    points(empty).any(|q| {
        let after = stones | (1 << q);
        let chain = reach(g, 1 << q, after);
        adjacent(g, chain) & area & !after != 0 && defense(g, area, after, border, dame)
    })
}

// Every point touches the same defending chain. The defender can wait
// outside. Each local attack must have a reply joining that chain, so
// the room shrinks even if the reply captures stones.
fn survives(g: &Graph, area: u8, stones: u8) -> bool {
    let empty = area & !stones;
    if empty.count_ones() < 2 {
        return false;
    }
    points(empty).all(|q| {
        let after = stones | (1 << q);
        let air = empty ^ (1 << q);
        if adjacent(g, reach(g, 1 << q, after)) & air == 0 {
            return true; // Illegal suicide. The defender still has other air.
        }
        points(air).any(|reply| {
            let rest = area ^ (1 << reply);
            // A split seals two eyes. Each part has air after captures.
            if reach(g, rest & rest.wrapping_neg(), rest) != rest {
                return true;
            }
            let survivors = reach(g, after & adjacent(g, rest & !after), after);
            survives(g, rest, survivors)
        })
    })
}

fn write_table(name: &str, table: BTreeMap<u32, u64>) {
    let mut out = String::from("&[\n");
    for (key, wins) in table {
        writeln!(out, "    ({key}, {wins}),").unwrap();
    }
    out.push(']');
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(path.join(name), out).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut shapes = BTreeSet::from([vec![(0, 0)]]);
    let mut table = BTreeMap::new();
    let mut life = BTreeMap::new();
    for n in 1..=6 {
        if n > 1 {
            shapes = grow(shapes);
        }
        let area = (1u8 << n) - 1;
        for g in shapes.iter().map(graph).collect::<BTreeSet<_>>() {
            // In the center every missing neighbor belongs to the target.
            let mut border = 0;
            let mut key = 1u32;
            for i in points(area) {
                if g[i].count_ones() < 4 {
                    border |= 1 << i;
                }
                // Five bits suffice for edges to earlier points.
                key = (key << 5) | u32::from(g[i] & ((1 << i) - 1));
            }
            let mut wins = 0u64;
            let mut alive = 0u64;
            for stones in 0..area {
                if defense(&g, area, stones, border, true)
                    && defense(&g, area, stones, border, false)
                {
                    wins |= 1u64 << stones;
                }
                if border == area && survives(&g, area, stones) {
                    alive |= 1u64 << stones;
                }
            }
            assert_eq!(alive & wins, 0);
            if alive != 0 {
                assert!(life.insert(key, alive).is_none());
            }
            if wins != 0 {
                assert!(table.insert(key, wins).is_none());
            }
        }
    }
    write_table("pocket_table.rs", table);
    write_table("live_pocket_table.rs", life);
}
