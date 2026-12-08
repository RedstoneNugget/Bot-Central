//! Walking for Bedrock bots: plans a path through the known world (see `world.rs`),
//! walks it tick by tick, jumps up single blocks and falls with gravity.
//! Positions are feet positions; player packets carry eye height.

use crate::world::{Cell, World};
use std::collections::{HashMap, VecDeque};

pub const EYE: f32 = 1.62;
const SPEED: f32 = 0.215; // blocks per tick (normal walking)
const JUMP: f32 = 0.42; // vertical speed at the start of a jump
const GRAVITY: f32 = 0.08;
const DRAG: f32 = 0.98;

type Block = (i32, i32, i32);

#[derive(Default)]
pub struct Mover {
    pub pos: (f32, f32, f32),
    pub yaw: f32,
    pub delta: (f32, f32, f32),
    pub goal: Option<(f32, f32, f32)>,
    pub follow: Option<String>,
    /// Trail of the followed player: used when no path can be planned.
    pub trail: VecDeque<(f32, f32, f32)>,
    /// Other players: runtime id -> (name, position)
    pub players: HashMap<u64, (String, (f32, f32, f32))>,
    pub spawned: bool,
    pub ack_teleport: bool,
    pub tick: u64,
    /// Planned path (feet blocks) and the block it was planned to.
    path: VecDeque<Block>,
    planned_to: Option<Block>,
    replan_in: u32,
    vy: f32,
    pub on_ground: bool,
    /// true in the tick a jump starts (sent to the server as input)
    pub jumped: bool,
    pub pitch: f32,
}

fn dist3(a: (f32, f32, f32), b: (f32, f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

fn block_of(p: (f32, f32, f32)) -> Block {
    (p.0.floor() as i32, (p.1 + 0.01).floor() as i32, p.2.floor() as i32)
}

impl Mover {
    pub fn find(&self, name: &str) -> Option<(f32, f32, f32)> {
        let want = name.trim().trim_start_matches('.').to_lowercase();
        self.players
            .values()
            .find(|(n, _)| n.trim_start_matches('.').to_lowercase() == want)
            .map(|(_, p)| *p)
    }

    /// Small server correction: take its position, keep the plan unless we are far off.
    pub fn correct_to(&mut self, p: (f32, f32, f32)) {
        let off = dist3(self.pos, p);
        self.pos = p;
        if off > 1.2 {
            self.path.clear();
            self.planned_to = None;
        }
    }

    /// The server moved us (teleport or correction): forget the plan.
    pub fn reset_to(&mut self, p: (f32, f32, f32)) {
        self.pos = p;
        self.vy = 0.0;
        self.path.clear();
        self.planned_to = None;
        self.trail.clear();
    }

    /// One tick: moves our position and returns whether we are walking.
    pub fn step(&mut self, world: &World) -> bool {
        self.tick += 1;
        self.delta = (0.0, 0.0, 0.0);
        self.jumped = false;
        let start = self.pos;

        let (target, keep) = match &self.follow {
            Some(n) => (self.find(n), 2.0),
            None => (self.goal, 0.4),
        };
        let mut walking = false;
        if let Some(t) = target {
            let flat = ((t.0 - self.pos.0).powi(2) + (t.2 - self.pos.2).powi(2)).sqrt();
            if flat <= keep && (t.1 - self.pos.1).abs() < 1.5 {
                if self.follow.is_none() {
                    self.goal = None;
                }
                self.path.clear();
                self.trail.clear();
            } else {
                walking = self.walk_towards(world, t);
            }
        }

        self.apply_gravity(world);
        self.delta = (self.pos.0 - start.0, self.pos.1 - start.1, self.pos.2 - start.2);
        walking
    }

    pub fn path_len(&self) -> usize {
        self.path.len()
    }

    fn walk_towards(&mut self, world: &World, t: (f32, f32, f32)) -> bool {
        let goal = block_of(t);
        // plan again when there is no plan, the target moved away, or every 2 seconds
        self.replan_in = self.replan_in.saturating_sub(1);
        let target_moved = self.planned_to.is_none_or(|p| (p.0 - goal.0).abs() + (p.2 - goal.2).abs() > 2);
        if self.path.is_empty() || target_moved || self.replan_in == 0 {
            self.replan_in = 40;
            self.planned_to = Some(goal);
            self.path = world.find_path(block_of(self.pos), goal, 8000).map(VecDeque::from).unwrap_or_default();
        }
        if self.follow.is_some() {
            // remember where the player walked, as a fallback route
            if self.trail.back().is_none_or(|l| dist3(*l, t) > 0.25) {
                self.trail.push_back(t);
            }
            while self.trail.len() > 600 {
                self.trail.pop_front();
            }
        }

        // next waypoint: from the plan, else the trail (follow) or straight (go to)
        let next = if let Some(&wp) = self.path.front() {
            (wp.0 as f32 + 0.5, wp.1 as f32, wp.2 as f32 + 0.5)
        } else if self.follow.is_some() {
            match self.trail.front() {
                Some(&p) => p,
                None => return false,
            }
        } else {
            t
        };

        let (dx, dz) = (next.0 - self.pos.0, next.2 - self.pos.2);
        let flat = (dx * dx + dz * dz).sqrt();
        // step up: jump when the next block is higher and we stand on the ground
        if next.1 > self.pos.1 + 0.5 && self.on_ground && flat < 1.6 {
            self.vy = JUMP;
            self.on_ground = false;
            self.jumped = true;
        }
        if flat > 0.001 {
            let s = SPEED.min(flat);
            let (nx, nz) = (self.pos.0 + dx / flat * s, self.pos.2 + dz / flat * s);
            // don't walk into a wall; wait until the jump lifts us over it
            let body = (nx.floor() as i32, (self.pos.1 + 0.01).floor() as i32, nz.floor() as i32);
            let blocked = world.cell(body.0, body.1, body.2) == Cell::Solid || world.cell(body.0, body.1 + 1, body.2) == Cell::Solid;
            if !blocked {
                self.pos.0 = nx;
                self.pos.2 = nz;
            } else if self.path.is_empty() {
                // nothing planned and a wall ahead: give up this route, plan again soon
                self.replan_in = self.replan_in.min(5);
            }
            self.yaw = (-dx).atan2(dz).to_degrees();
        }
        // reached the waypoint?
        if flat < 0.2 && (next.1 - self.pos.1).abs() < 0.6 {
            if !self.path.is_empty() {
                self.path.pop_front();
            } else if self.follow.is_some() {
                self.trail.pop_front();
            }
        }
        true
    }

    fn apply_gravity(&mut self, world: &World) {
        let b = block_of(self.pos);
        if world.cell(b.0, b.1 - 1, b.2) == Cell::Unknown && world.cell(b.0, b.1, b.2) == Cell::Unknown {
            return; // no world data here: don't guess, keep the height
        }
        self.pos.1 += self.vy;
        self.vy = (self.vy - GRAVITY) * DRAG;
        let b = block_of(self.pos);
        if let Some(gy) = world.ground_below(b.0, b.1 + 1, b.2, 6) {
            if self.pos.1 <= gy as f32 + 0.001 && self.vy <= 0.0 {
                self.pos.1 = gy as f32;
                self.vy = 0.0;
                self.on_ground = true;
                return;
            }
        }
        self.on_ground = false;
        if self.vy < -3.9 {
            self.vy = -3.9;
        }
    }

    /// Goal `blocks` blocks ahead in the looking direction.
    pub fn forward(&mut self, blocks: f32) {
        let r = self.yaw.to_radians();
        self.goal = Some((self.pos.0 - r.sin() * blocks, self.pos.1, self.pos.2 + r.cos() * blocks));
    }
}
