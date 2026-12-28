//! Procedural edge-connected corridor generator and Pac-Man / Snake simulation.

use evoker_core::config::{GreeterDensity, GreeterStyle};

/// Cardinal directions: 0 = N, 1 = E, 2 = S, 3 = W.
pub const DIRS: [(i32, i32); 4] = [(-1, 0), (0, 1), (1, 0), (0, -1)];
const OPP: [usize; 4] = [2, 3, 0, 1];

/// Lightweight deterministic `xorshift64` PRNG (zero external crate dependency).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    #[must_use]
    pub const fn from_seed(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    #[must_use]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[must_use]
    pub fn gen_range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        usize::try_from(self.next_u64() % u64::try_from(upper).unwrap_or(1)).unwrap_or(0)
    }

    #[must_use]
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        den > 0 && (self.next_u64() % den) < num
    }

    #[must_use]
    pub fn next_f32(&mut self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let v = (self.next_u64() >> 40) as f32 / ((1u64 << 24) as f32);
        v
    }
}

/// Inclusive grid cell bounds of the central safe zone reserved for the welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafeZone {
    pub r0: usize,
    pub r1: usize,
    pub c0: usize,
    pub c1: usize,
}

/// Logical pixel rectangle of the central welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgePortal {
    pub r: usize,
    pub c: usize,
    pub inward_dir: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacMan {
    pub r: usize,
    pub c: usize,
    pub dir: usize,
    pub mouth_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ghost {
    pub r: usize,
    pub c: usize,
    pub dir: usize,
    pub color_idx: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snake {
    pub segments: Vec<(usize, usize)>,
    pub dir: usize,
    pub max_len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScorePop {
    pub r: usize,
    pub c: usize,
    pub text: &'static str,
    pub ttl: u16,
    pub is_food: bool,
}

/// Procedural corridor grid and active simulation entities.
#[derive(Debug, Clone)]
pub struct GreeterMaze {
    pub view_w: u32,
    pub view_h: u32,
    pub cell_size: u32,
    pub cols: usize,
    pub rows: usize,
    pub offset_x: i32,
    pub offset_y: i32,
    pub safe_zone: SafeZone,
    pub card_rect: CardRect,
    pub grid: Vec<bool>,
    pub birth_step: Vec<i32>,
    pub max_birth_step: i32,
    pub pellets: Vec<i32>,
    pub edge_portals: Vec<EdgePortal>,
    pub pacmen: Vec<PacMan>,
    pub ghosts: Vec<Ghost>,
    pub snakes: Vec<Snake>,
    pub foods: Vec<(usize, usize)>,
    pub pops: Vec<ScorePop>,
    rng: Rng,
}

impl GreeterMaze {
    #[must_use]
    pub fn new(view_w: u32, view_h: u32, density: GreeterDensity, seed: u64) -> Self {
        let w = view_w.max(320);
        let h = view_h.max(240);
        let cell_size = if w < 700 {
            22
        } else if w > 1600 {
            30
        } else {
            26
        };
        let cols = usize::try_from((w / cell_size).max(16)).unwrap_or(16);
        let rows = usize::try_from((h / cell_size).max(12)).unwrap_or(12);
        let grid_w = u32::try_from(cols).unwrap_or(16).saturating_mul(cell_size);
        let grid_h = u32::try_from(rows).unwrap_or(12).saturating_mul(cell_size);
        let offset_x = i32::try_from(w.saturating_sub(grid_w) / 2).unwrap_or(0);
        let offset_y = i32::try_from(h.saturating_sub(grid_h) / 2).unwrap_or(0);

        let card_w = ((w * 44) / 100).clamp(300, 540).min(w.saturating_sub(32));
        let card_h = ((h * 27) / 100).clamp(184, 224).min(h.saturating_sub(48));
        let card_rect = CardRect {
            x: i32::try_from(w.saturating_sub(card_w) / 2).unwrap_or(0),
            y: i32::try_from(h.saturating_sub(card_h) / 2).unwrap_or(0),
            w: card_w,
            h: card_h,
        };

        let pad = ((cell_size * 9) / 10) as i32;
        let cs_i = i32::try_from(cell_size).unwrap_or(26);
        let c0 = ((card_rect.x - pad - offset_x).div_euclid(cs_i))
            .max(2)
            .min(i32::try_from(cols.saturating_sub(3)).unwrap_or(2));
        let c1 = (((card_rect.x + card_rect.w as i32 + pad - offset_x) + cs_i - 1)
            .div_euclid(cs_i))
        .max(c0)
        .min(i32::try_from(cols.saturating_sub(3)).unwrap_or(2));
        let r0 = ((card_rect.y - pad - offset_y).div_euclid(cs_i))
            .max(2)
            .min(i32::try_from(rows.saturating_sub(3)).unwrap_or(2));
        let r1 = (((card_rect.y + card_rect.h as i32 + pad - offset_y) + cs_i - 1)
            .div_euclid(cs_i))
        .max(r0)
        .min(i32::try_from(rows.saturating_sub(3)).unwrap_or(2));

        let safe_zone = SafeZone {
            r0: usize::try_from(r0).unwrap_or(2),
            r1: usize::try_from(r1).unwrap_or(2),
            c0: usize::try_from(c0).unwrap_or(2),
            c1: usize::try_from(c1).unwrap_or(2),
        };

        let total = rows.saturating_mul(cols);
        let mut maze = Self {
            view_w: w,
            view_h: h,
            cell_size,
            cols,
            rows,
            offset_x,
            offset_y,
            safe_zone,
            card_rect,
            grid: vec![false; total],
            birth_step: vec![-1; total],
            max_birth_step: 1,
            pellets: vec![0; total],
            edge_portals: Vec::new(),
            pacmen: Vec::new(),
            ghosts: Vec::new(),
            snakes: Vec::new(),
            foods: Vec::new(),
            pops: Vec::new(),
            rng: Rng::from_seed(seed),
        };
        maze.generate(density);
        maze
    }

    #[inline]
    #[must_use]
    pub const fn idx(&self, r: usize, c: usize) -> usize {
        r * self.cols + c
    }

    #[cfg(test)]
    #[inline]
    #[must_use]
    pub fn is_corridor(&self, r: usize, c: usize) -> bool {
        r < self.rows && c < self.cols && self.grid[self.idx(r, c)]
    }

    #[inline]
    #[must_use]
    pub const fn in_safe_zone(&self, r: usize, c: usize) -> bool {
        r >= self.safe_zone.r0
            && r <= self.safe_zone.r1
            && c >= self.safe_zone.c0
            && c <= self.safe_zone.c1
    }

    fn in_bounds_i(&self, r: i32, c: i32) -> Option<(usize, usize)> {
        if r >= 0 && c >= 0 {
            let ur = usize::try_from(r).ok()?;
            let uc = usize::try_from(c).ok()?;
            if ur < self.rows && uc < self.cols {
                return Some((ur, uc));
            }
        }
        None
    }

    fn would_form_2x2(&self, r: usize, c: usize) -> bool {
        const CHECKS: [[(i32, i32); 3]; 4] = [
            [(-1, 0), (0, -1), (-1, -1)],
            [(-1, 0), (0, 1), (-1, 1)],
            [(1, 0), (0, -1), (1, -1)],
            [(1, 0), (0, 1), (1, 1)],
        ];
        let ri = i32::try_from(r).unwrap_or(0);
        let ci = i32::try_from(c).unwrap_or(0);
        for tri in CHECKS {
            if tri.iter().all(|&(dr, dc)| {
                self.in_bounds_i(ri + dr, ci + dc)
                    .is_some_and(|(nr, nc)| self.grid[self.idx(nr, nc)])
            }) {
                return true;
            }
        }
        false
    }

    fn generate(&mut self, density: GreeterDensity) {
        self.grid.fill(false);
        self.birth_step.fill(-1);
        self.pellets.fill(0);
        self.edge_portals.clear();
        self.max_birth_step = 1;

        let target_corridors = match density {
            GreeterDensity::Low => 5,
            GreeterDensity::Medium => 8,
            GreeterDensity::High => 11,
        };

        let mut starts: Vec<(usize, usize)> = Vec::new();
        for k in 0..target_corridors {
            let edge = k % 4;
            let mut found = None;
            for _ in 0..20 {
                let (sr, sc, dir) = match edge {
                    0 => (0, 2 + self.rng.gen_range(self.cols.saturating_sub(4)), 2),
                    1 => (
                        2 + self.rng.gen_range(self.rows.saturating_sub(4)),
                        self.cols - 1,
                        3,
                    ),
                    2 => (
                        self.rows - 1,
                        2 + self.rng.gen_range(self.cols.saturating_sub(4)),
                        0,
                    ),
                    _ => (2 + self.rng.gen_range(self.rows.saturating_sub(4)), 0, 1),
                };
                let near_existing = starts
                    .iter()
                    .any(|&(pr, pc)| pr.abs_diff(sr) + pc.abs_diff(sc) < 3);
                if !near_existing && !self.in_safe_zone(sr, sc) {
                    found = Some((sr, sc, dir));
                    break;
                }
            }
            let Some((mut r, mut c, mut dir)) = found else {
                continue;
            };
            starts.push((r, c));

            let mut seg_len = 3 + self.rng.gen_range(5);
            let mut local_step = 0i32;
            let mut carved = 0usize;

            let start_idx = self.idx(r, c);
            if !self.grid[start_idx] {
                self.grid[start_idx] = true;
                self.birth_step[start_idx] = local_step;
            }

            let max_steps = ((self.rows + self.cols) * 9) / 10;
            for _ in 0..max_steps {
                let can_forward = self.can_carve_dir(r, c, dir);
                if !can_forward || seg_len == 0 {
                    let mut turn_dirs = [(dir + 1) % 4, (dir + 3) % 4];
                    if self.rng.chance(1, 2) {
                        turn_dirs.swap(0, 1);
                    }
                    let mut turned = false;
                    for td in turn_dirs {
                        if self.can_carve_dir(r, c, td) {
                            dir = td;
                            seg_len = 3 + self.rng.gen_range(6);
                            turned = true;
                            break;
                        }
                    }
                    if !turned && !can_forward {
                        break;
                    }
                }

                let Some((nr, nc)) = self.next_carve_cell(r, c, dir) else {
                    break;
                };
                r = nr;
                c = nc;
                seg_len = seg_len.saturating_sub(1);
                local_step += 1;
                carved += 1;

                let cell_idx = self.idx(r, c);
                if !self.grid[cell_idx] {
                    self.grid[cell_idx] = true;
                    self.birth_step[cell_idx] = local_step;
                    if local_step > self.max_birth_step {
                        self.max_birth_step = local_step;
                    }
                } else if carved > 4 && self.rng.chance(65, 100) {
                    break;
                }

                if carved > 5 && (r == 0 || r == self.rows - 1 || c == 0 || c == self.cols - 1) {
                    break;
                }
            }
        }

        for r in 0..self.rows {
            for c in 0..self.cols {
                let idx = self.idx(r, c);
                if !self.grid[idx] {
                    continue;
                }
                self.pellets[idx] = 1;
                let inward = if r == 0 {
                    Some(2)
                } else if r == self.rows - 1 {
                    Some(0)
                } else if c == 0 {
                    Some(1)
                } else if c == self.cols - 1 {
                    Some(3)
                } else {
                    None
                };
                if let Some(inward_dir) = inward {
                    self.edge_portals.push(EdgePortal { r, c, inward_dir });
                }
            }
        }

        self.spawn_entities();
    }

    fn next_carve_cell(&self, r: usize, c: usize, dir: usize) -> Option<(usize, usize)> {
        let (dr, dc) = DIRS[dir];
        let (nr, nc) = self.in_bounds_i(
            i32::try_from(r).ok()?.checked_add(dr)?,
            i32::try_from(c).ok()?.checked_add(dc)?,
        )?;
        if self.in_safe_zone(nr, nc) || self.would_form_2x2(nr, nc) {
            return None;
        }
        Some((nr, nc))
    }

    fn can_carve_dir(&self, r: usize, c: usize, dir: usize) -> bool {
        self.next_carve_cell(r, c, dir).is_some()
    }

    fn random_corridor_cell(&mut self) -> (usize, usize) {
        let mut count = 0usize;
        let mut chosen = (0, 0);
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.grid[self.idx(r, c)] {
                    count += 1;
                    if self.rng.gen_range(count) == 0 {
                        chosen = (r, c);
                    }
                }
            }
        }
        chosen
    }

    fn random_edge_portal(&mut self) -> EdgePortal {
        if !self.edge_portals.is_empty() {
            let i = self.rng.gen_range(self.edge_portals.len());
            return self.edge_portals[i];
        }
        let (r, c) = self.random_corridor_cell();
        EdgePortal {
            r,
            c,
            inward_dir: 1,
        }
    }

    fn valid_dirs(&self, r: usize, c: usize) -> ([usize; 4], usize) {
        let mut out = [0usize; 4];
        let mut len = 0usize;
        let ri = i32::try_from(r).unwrap_or(0);
        let ci = i32::try_from(c).unwrap_or(0);
        for (d, &(dr, dc)) in DIRS.iter().enumerate() {
            if let Some((nr, nc)) = self.in_bounds_i(ri + dr, ci + dc)
                && self.grid[self.idx(nr, nc)]
            {
                out[len] = d;
                len += 1;
            }
        }
        (out, len)
    }

    pub fn spawn_entities(&mut self) {
        self.pacmen.clear();
        self.ghosts.clear();
        self.snakes.clear();
        self.foods.clear();
        self.pops.clear();

        for i in 0..2 {
            let p = self.random_edge_portal();
            self.pacmen.push(PacMan {
                r: p.r,
                c: p.c,
                dir: p.inward_dir,
                mouth_open: i % 2 == 0,
            });
        }

        for i in 0..4 {
            let (r, c) = self.random_corridor_cell();
            let (dirs, len) = self.valid_dirs(r, c);
            let dir = if len > 0 {
                dirs[self.rng.gen_range(len)]
            } else {
                1
            };
            self.ghosts.push(Ghost {
                r,
                c,
                dir,
                color_idx: i % 4,
            });
        }

        for i in 0..2 {
            let p = self.random_edge_portal();
            self.snakes.push(Snake {
                segments: vec![(p.r, p.c)],
                dir: p.inward_dir,
                max_len: 7 + i * 2,
            });
        }

        for _ in 0..5 {
            let cell = self.random_corridor_cell();
            self.foods.push(cell);
        }
    }

    fn step_mover<F>(&mut self, r: &mut usize, c: &mut usize, dir: &mut usize, score_dir: F)
    where
        F: Fn(&Self, usize, usize, usize, &mut Rng) -> f32,
    {
        let (valid, valid_len) = self.valid_dirs(*r, *c);
        if valid_len == 0 {
            return;
        }

        let (dr, dc) = DIRS[*dir];
        let ri = i32::try_from(*r).unwrap_or(0);
        let ci = i32::try_from(*c).unwrap_or(0);
        if self.in_bounds_i(ri + dr, ci + dc).is_none() && self.edge_portals.len() > 1 {
            let mut count = 0usize;
            let mut dest = self.edge_portals[0];
            for &p in &self.edge_portals {
                if p.r != *r || p.c != *c {
                    count += 1;
                    if self.rng.gen_range(count) == 0 {
                        dest = p;
                    }
                }
            }
            *r = dest.r;
            *c = dest.c;
            *dir = dest.inward_dir;
            return;
        }

        let mut choices = [0usize; 4];
        let mut choice_len = 0usize;
        for &d in &valid[..valid_len] {
            if d != OPP[*dir] {
                choices[choice_len] = d;
                choice_len += 1;
            }
        }
        if choice_len == 0 {
            choices[..valid_len].copy_from_slice(&valid[..valid_len]);
            choice_len = valid_len;
        }

        let chosen = if choice_len == 1 {
            choices[0]
        } else {
            let mut best_dir = choices[0];
            let mut best_score = f32::NEG_INFINITY;
            // Temporarily split rng out to avoid borrowing self mutably while reading self.
            let mut rng = self.rng.clone();
            for &d in &choices[..choice_len] {
                let sc = score_dir(self, *r, *c, d, &mut rng);
                if sc > best_score {
                    best_score = sc;
                    best_dir = d;
                }
            }
            self.rng = rng;
            best_dir
        };

        *dir = chosen;
        let (cdr, cdc) = DIRS[chosen];
        if let Some((nr, nc)) = self.in_bounds_i(ri + cdr, ci + cdc) {
            *r = nr;
            *c = nc;
        }
    }

    /// Advances the corridor simulation by one frame tick.
    pub fn step(&mut self, style: GreeterStyle, fps: u8) {
        if style == GreeterStyle::Minimal {
            return;
        }

        for idx in 0..self.grid.len() {
            if self.grid[idx] && self.pellets[idx] <= 0 {
                self.pellets[idx] += 1;
            }
        }

        self.pops.retain_mut(|p| {
            p.ttl = p.ttl.saturating_sub(1);
            p.ttl > 0
        });

        let fps_i = i32::from(fps.max(4));
        match style {
            GreeterStyle::Pacman => self.step_pacman(fps_i),
            GreeterStyle::Snake => self.step_snake(fps_i),
            GreeterStyle::Minimal => {}
        }
    }

    fn step_pacman(&mut self, fps_i: i32) {
        for i in 0..self.pacmen.len() {
            let mut pm = self.pacmen[i];
            pm.mouth_open = !pm.mouth_open;
            self.step_mover(&mut pm.r, &mut pm.c, &mut pm.dir, |m, r, c, d, rng| {
                let (dr, dc) = DIRS[d];
                let nr = usize::try_from(i32::try_from(r).unwrap_or(0) + dr).unwrap_or(r);
                let nc = usize::try_from(i32::try_from(c).unwrap_or(0) + dc).unwrap_or(c);
                let mut score = rng.next_f32() * 1.5;
                if m.pellets[m.idx(nr, nc)] > 0 {
                    score += 2.0;
                }
                let min_dist = m
                    .ghosts
                    .iter()
                    .map(|g| g.r.abs_diff(nr) + g.c.abs_diff(nc))
                    .min()
                    .unwrap_or(999);
                #[allow(clippy::cast_precision_loss)]
                let bonus = (14usize.saturating_sub(min_dist)) as f32 * 0.35;
                score + bonus
            });
            let idx = self.idx(pm.r, pm.c);
            if self.pellets[idx] > 0 {
                self.pellets[idx] = -(fps_i * 14);
            }
            self.pacmen[i] = pm;
        }

        for i in 0..self.ghosts.len() {
            let mut g = self.ghosts[i];
            self.step_mover(&mut g.r, &mut g.c, &mut g.dir, |m, r, c, d, rng| {
                let (dr, dc) = DIRS[d];
                let nr = usize::try_from(i32::try_from(r).unwrap_or(0) + dr).unwrap_or(r);
                let nc = usize::try_from(i32::try_from(c).unwrap_or(0) + dc).unwrap_or(c);
                let min_dist = m
                    .pacmen
                    .iter()
                    .map(|pm| pm.r.abs_diff(nr) + pm.c.abs_diff(nc))
                    .min()
                    .unwrap_or(999);
                #[allow(clippy::cast_precision_loss)]
                let dist_score = min_dist as f32 * 0.4;
                dist_score + rng.next_f32() * 2.5
            });
            self.ghosts[i] = g;
        }

        let pop_ttl = u16::try_from((fps_i * 7 / 10).max(6)).unwrap_or(6);
        for pm_idx in 0..self.pacmen.len() {
            let pm = self.pacmen[pm_idx];
            for g_idx in 0..self.ghosts.len() {
                let g = self.ghosts[g_idx];
                if pm.r.abs_diff(g.r) + pm.c.abs_diff(g.c) <= 1 {
                    let text = if self.rng.chance(1, 2) { "+200" } else { "*" };
                    self.pops.push(ScorePop {
                        r: g.r,
                        c: g.c,
                        text,
                        ttl: pop_ttl,
                        is_food: false,
                    });
                    let portal = self.random_edge_portal();
                    self.ghosts[g_idx].r = portal.r;
                    self.ghosts[g_idx].c = portal.c;
                    self.ghosts[g_idx].dir = portal.inward_dir;
                }
            }
        }
    }

    fn step_snake(&mut self, fps_i: i32) {
        let pop_ttl = u16::try_from((fps_i / 2).max(5)).unwrap_or(5);
        for i in 0..self.snakes.len() {
            let (mut r, mut c) = self.snakes[i].segments[0];
            let mut dir = self.snakes[i].dir;
            self.step_mover(&mut r, &mut c, &mut dir, |m, sr, sc, d, rng| {
                let (dr, dc) = DIRS[d];
                let nr = usize::try_from(i32::try_from(sr).unwrap_or(0) + dr).unwrap_or(sr);
                let nc = usize::try_from(i32::try_from(sc).unwrap_or(0) + dc).unwrap_or(sc);
                let min_dist = m
                    .foods
                    .iter()
                    .map(|&(fr, fc)| fr.abs_diff(nr) + fc.abs_diff(nc))
                    .min()
                    .unwrap_or(999);
                #[allow(clippy::cast_precision_loss)]
                let bonus = (18usize.saturating_sub(min_dist)) as f32 * 0.4;
                bonus + rng.next_f32() * 1.8
            });
            self.snakes[i].dir = dir;
            self.snakes[i].segments.insert(0, (r, c));

            let mut ate = false;
            for f_idx in 0..self.foods.len() {
                if self.foods[f_idx] == (r, c) {
                    ate = true;
                    self.pops.push(ScorePop {
                        r,
                        c,
                        text: "+1",
                        ttl: pop_ttl,
                        is_food: true,
                    });
                    self.foods[f_idx] = self.random_corridor_cell();
                    if self.snakes[i].max_len < 14 {
                        self.snakes[i].max_len += 1;
                    }
                    break;
                }
            }
            if !ate && self.snakes[i].segments.len() > self.snakes[i].max_len {
                self.snakes[i].segments.pop();
            }
        }
    }
}
