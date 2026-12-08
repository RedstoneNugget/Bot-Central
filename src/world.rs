//! What the bot knows about the world: blocks from the chunks the server sends,
//! plus path finding on top of that.
//!
//! The server sends block "runtime ids" without names. So the bot learns which ids
//! it can walk through: every block where it or another player stands is passable
//! (air, grass, flowers …). Everything else counts as solid.

use std::collections::{BinaryHeap, HashMap, HashSet};

/// One 16×16×16 section: palette indices per block plus the palette.
/// Indices are stored as bytes when the palette is small (almost always) to save RAM.
struct Section {
    idx: Idx,
    palette: Vec<u32>,
}

enum Idx {
    Single,
    Byte(Box<[u8; 4096]>),
    Wide(Box<[u16; 4096]>),
}

impl Idx {
    fn get(&self, i: usize) -> usize {
        match self {
            Idx::Single => 0,
            Idx::Byte(b) => b[i] as usize,
            Idx::Wide(w) => w[i] as usize,
        }
    }
    fn set(&mut self, i: usize, v: usize) {
        if v > 255 && !matches!(self, Idx::Wide(_)) {
            let mut w = Box::new([0u16; 4096]);
            for (k, x) in w.iter_mut().enumerate() {
                *x = self.get(k) as u16;
            }
            *self = Idx::Wide(w);
        } else if matches!(self, Idx::Single) && v != 0 {
            *self = Idx::Byte(Box::new([0u8; 4096]));
        }
        match self {
            Idx::Single => {}
            Idx::Byte(b) => b[i] = v as u8,
            Idx::Wide(w) => w[i] = v as u16,
        }
    }
}

impl Section {
    fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        let i = ((x as usize) << 8) | ((z as usize) << 4) | (y as usize);
        self.palette.get(self.idx.get(i)).copied().unwrap_or(0)
    }
    fn set(&mut self, x: i32, y: i32, z: i32, id: u32) {
        let i = ((x as usize) << 8) | ((z as usize) << 4) | (y as usize);
        let p = match self.palette.iter().position(|&v| v == id) {
            Some(p) => p,
            None => {
                self.palette.push(id);
                self.palette.len() - 1
            }
        };
        self.idx.set(i, p);
    }
}

#[derive(Default)]
pub struct World {
    /// (chunk x, section y, chunk z) -> section; `None` = section is all air
    sections: HashMap<(i32, i32, i32), Option<Section>>,
    /// chunk columns we received
    columns: HashSet<(i32, i32)>,
    /// ids known to be walk-through
    passable: HashSet<u32>,
    /// id of air, once known (an all-air section has no palette, so we learn it)
    air: Option<u32>,
}

/// What is at a block position.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cell {
    Unknown,
    Free,
    Solid,
}

impl World {
    pub fn chunk_count(&self) -> usize {
        self.columns.len()
    }

    /// Forgets chunks farther than `radius` chunks from (x, z), so memory stays small.
    pub fn forget_far(&mut self, x: f32, z: f32, radius: i32) {
        let (cx, cz) = ((x / 16.0).floor() as i32, (z / 16.0).floor() as i32);
        let far = |a: i32, b: i32| (a - cx).abs() > radius || (b - cz).abs() > radius;
        self.columns.retain(|&(a, b)| !far(a, b));
        self.sections.retain(|&(a, _, b), _| !far(a, b));
        self.sections.shrink_to_fit();
    }

    /// Reads the sub-chunks at the start of a LevelChunk payload (network format).
    pub fn load_chunk(&mut self, cx: i32, cz: i32, sub_count: u32, data: &[u8]) {
        if sub_count > 64 {
            return; // "request sub-chunks" mode – not used by the servers we saw
        }
        let mut r = Reader { b: data, p: 0 };
        self.columns.insert((cx, cz));
        for i in 0..sub_count as i32 {
            let Some(version) = r.u8() else { return };
            let (storages, sy) = match version {
                8 => (r.u8().unwrap_or(0), i - 4),
                9 => {
                    let n = r.u8().unwrap_or(0);
                    let y = r.u8().unwrap_or(0) as i8 as i32;
                    (n, y)
                }
                1 => (1, i - 4),
                _ => return, // unknown format: stop reading this chunk
            };
            if storages == 0 {
                self.sections.insert((cx, sy, cz), None);
                continue;
            }
            let mut first = None;
            for s in 0..storages {
                let Some(sec) = read_storage(&mut r) else { return };
                if s == 0 {
                    first = Some(sec);
                } // further storages are the water layer – ignored
            }
            self.sections.insert((cx, sy, cz), first);
        }
    }

    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u32) {
        let key = (x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        let (lx, ly, lz) = (x.rem_euclid(16), y.rem_euclid(16), z.rem_euclid(16));
        match self.sections.get_mut(&key) {
            Some(Some(sec)) => sec.set(lx, ly, lz, id),
            Some(slot @ None) => {
                // section was all air: create it with the learnt air id
                let air = self.air.unwrap_or(0);
                let mut sec = Section { idx: Idx::Single, palette: vec![air] };
                sec.set(lx, ly, lz, id);
                *slot = Some(sec);
            }
            None => {}
        }
    }

    fn raw(&self, x: i32, y: i32, z: i32) -> Option<Option<u32>> {
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        if !self.columns.contains(&(cx, cz)) {
            return None;
        }
        match self.sections.get(&(cx, y.div_euclid(16), cz)) {
            Some(Some(sec)) => Some(Some(sec.get(x.rem_euclid(16), y.rem_euclid(16), z.rem_euclid(16)))),
            // all-air section, or above/below the stored sections
            _ => Some(None),
        }
    }

    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        match self.raw(x, y, z) {
            None => Cell::Unknown,
            Some(None) => Cell::Free,
            Some(Some(id)) if Some(id) == self.air || self.passable.contains(&id) => Cell::Free,
            Some(Some(_)) => Cell::Solid,
        }
    }

    /// A player (or we) stands at these feet coordinates: both body blocks are passable.
    pub fn learn_standing(&mut self, x: f32, y: f32, z: f32) {
        let (bx, by, bz) = (x.floor() as i32, (y + 0.01).floor() as i32, z.floor() as i32);
        for dy in 0..2 {
            if let Some(Some(id)) = self.raw(bx, by + dy, bz) {
                self.passable.insert(id);
                if dy == 1 && self.air.is_none() {
                    self.air = Some(id); // the head block is almost always air
                }
            }
        }
    }

    fn walkable(&self, x: i32, y: i32, z: i32) -> bool {
        self.cell(x, y, z) == Cell::Free && self.cell(x, y + 1, z) == Cell::Free && self.cell(x, y - 1, z) == Cell::Solid
    }

    /// Height of the floor under a point (highest solid block at or below `y`), within `depth`.
    pub fn ground_below(&self, x: i32, y: i32, z: i32, depth: i32) -> Option<i32> {
        (0..=depth).map(|d| y - d).find(|&yy| self.cell(x, yy - 1, z) == Cell::Solid)
    }

    /// A* over block positions (feet). Moves: 8 directions, step up 1 (jump), drop up to 3.
    pub fn find_path(&self, start: (i32, i32, i32), goal: (i32, i32, i32), max_nodes: usize) -> Option<Vec<(i32, i32, i32)>> {
        type P = (i32, i32, i32);
        let h = |p: P| {
            let (dx, dy, dz) = ((p.0 - goal.0).abs(), (p.1 - goal.1).abs(), (p.2 - goal.2).abs());
            let (a, b) = (dx.max(dz), dx.min(dz));
            (a - b) as f32 + b as f32 * 1.414 + dy as f32
        };
        #[derive(PartialEq)]
        struct N(f32, P);
        impl Eq for N {}
        impl PartialOrd for N {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(o))
            }
        }
        impl Ord for N {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering {
                o.0.total_cmp(&self.0)
            }
        }
        let mut open = BinaryHeap::new();
        let mut came: HashMap<P, P> = HashMap::new();
        let mut cost: HashMap<P, f32> = HashMap::new();
        cost.insert(start, 0.0);
        open.push(N(h(start), start));
        let mut best = (h(start), start);
        let mut seen = 0;
        while let Some(N(_, cur)) = open.pop() {
            seen += 1;
            if seen > max_nodes {
                break;
            }
            let hc = h(cur);
            if hc < best.0 {
                best = (hc, cur);
            }
            if (cur.0 - goal.0).abs() <= 1 && (cur.2 - goal.2).abs() <= 1 && (cur.1 - goal.1).abs() <= 1 {
                best = (0.0, cur);
                break;
            }
            let g = cost[&cur];
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (nx, nz) = (cur.0 + dx, cur.2 + dz);
                let diag = dx != 0 && dz != 0;
                // diagonal only if both sides are open (no corner cutting)
                if diag && !(self.walk_through(cur.0 + dx, cur.1, cur.2) && self.walk_through(cur.0, cur.1, cur.2 + dz)) {
                    continue;
                }
                let step = if diag { 1.414 } else { 1.0 };
                let mut cand = Vec::with_capacity(2);
                if self.walkable(nx, cur.1, nz) {
                    cand.push(((nx, cur.1, nz), step));
                } else if !diag && self.walkable(nx, cur.1 + 1, nz) && self.cell(cur.0, cur.1 + 2, cur.2) == Cell::Free {
                    cand.push(((nx, cur.1 + 1, nz), step + 1.0)); // jump up one block
                } else if !diag && self.walk_through(nx, cur.1, nz) {
                    for d in 1..=3 {
                        if self.walkable(nx, cur.1 - d, nz) {
                            cand.push(((nx, cur.1 - d, nz), step + 0.5 * d as f32)); // drop down
                            break;
                        }
                        if self.cell(nx, cur.1 - d, nz) != Cell::Free {
                            break;
                        }
                    }
                }
                for (np, c) in cand {
                    let ng = g + c;
                    if cost.get(&np).is_none_or(|&old| ng < old) {
                        cost.insert(np, ng);
                        came.insert(np, cur);
                        open.push(N(ng + h(np), np));
                    }
                }
            }
        }
        // path to the goal, or to the closest point we could reach
        if best.1 == start {
            return None;
        }
        let mut path = vec![best.1];
        let mut p = best.1;
        while let Some(&prev) = came.get(&p) {
            if prev == start {
                break;
            }
            path.push(prev);
            p = prev;
        }
        path.reverse();
        Some(path)
    }

    fn walk_through(&self, x: i32, y: i32, z: i32) -> bool {
        self.cell(x, y, z) == Cell::Free && self.cell(x, y + 1, z) == Cell::Free
    }
}

fn read_storage(r: &mut Reader) -> Option<Section> {
    let header = r.u8()?;
    let bits = (header >> 1) as u32;
    if bits == 0 {
        let id = r.zigzag()? as u32;
        return Some(Section { idx: Idx::Single, palette: vec![id] });
    }
    if bits > 16 {
        return None;
    }
    let per_word = 32 / bits;
    let words = 4096usize.div_ceil(per_word as usize);
    let mut idx = vec![0u16; 4096];
    let mask = (1u32 << bits) - 1;
    let mut n = 0usize;
    for _ in 0..words {
        let w = r.u32()?;
        for k in 0..per_word {
            if n >= 4096 {
                break;
            }
            idx[n] = ((w >> (k * bits)) & mask) as u16;
            n += 1;
        }
    }
    let count = r.zigzag()?.max(0) as usize;
    let mut palette = Vec::with_capacity(count.min(4096));
    for _ in 0..count.min(4096) {
        palette.push(r.zigzag()? as u32);
    }
    let idx = if palette.len() <= 256 {
        let mut b = Box::new([0u8; 4096]);
        for (d, s) in b.iter_mut().zip(&idx) {
            *d = *s as u8;
        }
        Idx::Byte(b)
    } else {
        let mut w = Box::new([0u16; 4096]);
        w.copy_from_slice(&idx);
        Idx::Wide(w)
    };
    Some(Section { idx, palette })
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.p)?;
        self.p += 1;
        Some(v)
    }
    fn u32(&mut self) -> Option<u32> {
        let s = self.b.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn varint(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            v |= ((b & 0x7f) as u32) << (7 * i);
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    fn zigzag(&mut self) -> Option<i32> {
        let v = self.varint()?;
        Some(((v >> 1) as i32) ^ -((v & 1) as i32))
    }
}
