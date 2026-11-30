//! The blood, the sparks, the flash of light, the shake and the stop that make a hit felt (the
//! port of `combat.ts`).

use crate::gpu::{Blend, Gpu};
use crate::lights::CombatSettings;
use crate::particles::{Instance, ParticleBatch, ParticleShared};
use glam::{Mat4, Quat, Vec3};
use isorun_scene::{Element, Glow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactKind {
    Hit,
    Death,
    Hurt,
}

struct Spec {
    drops: f32,
    drop_speed: f32,
    sparks: f32,
    trauma: f32,
    punch: f32,
    light: f32,
    pool: f32,
    stop: f32,
}

fn spec(kind: ImpactKind) -> Spec {
    match kind {
        ImpactKind::Hit => Spec { drops: 10.0, drop_speed: 2.2, sparks: 8.0, trauma: 0.4, punch: 0.3, light: 1.0, pool: 0.0, stop: 1.0 },
        ImpactKind::Hurt => Spec { drops: 8.0, drop_speed: 2.0, sparks: 6.0, trauma: 0.6, punch: 0.5, light: 1.0, pool: 0.0, stop: 1.0 },
        ImpactKind::Death => Spec { drops: 30.0, drop_speed: 3.0, sparks: 16.0, trauma: 0.8, punch: 1.0, light: 1.8, pool: 0.9, stop: 1.8 },
    }
}

const MAX_DROPS: usize = 256;
const MAX_SPARKS: usize = 320;
const MAX_SPLATS: usize = 160;
const GRAVITY: f32 = 9.8;
const SPARK_GRAVITY: f32 = 3.0;
const IMPACT_HEIGHT: f32 = 0.45;
const SPLAT_HEIGHT: f32 = 0.012;
const DROP_SPLAT_SCALE: f32 = 3.5;
const POOL_GROW_SECONDS: f32 = 0.8;
const DROP_GROW_SECONDS: f32 = 0.08;
const STREAK: f32 = 0.035;
const TRAUMA_DECAY: f32 = 1.8;
const PUNCH_DECAY: f32 = 6.0;
const LIGHT_DECAY: f32 = 14.0;
const SHAKE_CELLS: f32 = 0.18;
const SHAKE_ROLL: f32 = 1.5 * std::f32::consts::PI / 180.0;
const SHAKE_FREQUENCY: f32 = 31.0;
const PUNCH_ZOOM: f32 = 0.05;
const LIGHT_INTENSITY: f32 = 10.0;
/// The flash of a plain blow.
const BLOW_LIGHT: u32 = 0xffd8a8;
/// The sparks off a shield: gold, flying back at the attacker.
const BLOCK_COLOUR: u32 = 0xffd36a;
const BLOCK_SPARKS: f32 = 16.0;
/// The sparks of an element on top of a blow's own.
const ELEMENT_SPARKS: f32 = 22.0;
/// The motes of a spell's glow, around and over the actor.
const GLOW_MOTES: usize = 30;

/// The colour of an element's sparks and flash.
fn element_colour(e: Element) -> Option<u32> {
    match e {
        Element::Physical => None,
        Element::Fire => Some(0xff8a2a),
        Element::Cold => Some(0xa8e8ff),
        Element::Electric => Some(0xc8d4ff),
        Element::Poison => Some(0x8cff4a),
        Element::Acid => Some(0xd8ff30),
        Element::Drain => Some(0xa04dff),
        Element::Holy => Some(0xfff0a0),
        Element::Magic => Some(0xd070ff),
    }
}

fn glow_colour(g: Glow) -> u32 {
    match g {
        Glow::Heal => 0x6cff8a,
        Glow::Buff => 0xffd25a,
        Glow::Debuff => 0x9a5cff,
        Glow::Blink => 0x9ad8ff,
    }
}

/// A small generator for the effects' scatter: it need not be Math.random, only look random.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + self.next() * (max - min)
    }
}

#[derive(Clone, Copy)]
struct Particle {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
    /// its own colour, 0xRRGGBB; 0 takes its batch's
    tint: u32,
    /// how fast it falls: below 0 it rises, as a flame's spark
    gravity: f32,
}

#[derive(Clone, Copy)]
struct Splat {
    x: f32,
    z: f32,
    size: f32,
    angle: f32,
    age: f32,
    grow: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shake {
    pub x: f32,
    pub y: f32,
    pub roll: f32,
    pub zoom: f32,
}

pub struct CombatLayer {
    settings: CombatSettings,
    shared: ParticleShared,
    drops_batch: ParticleBatch,
    sparks_batch: ParticleBatch,
    splats_batch: ParticleBatch,
    drops: Vec<Particle>,
    sparks: Vec<Particle>,
    splats: Vec<Splat>,
    next_splat: usize,
    trauma: f32,
    punch: f32,
    light_amount: f32,
    light_at: Vec3,
    time: f32,
    rng: Rng,
    colour_set: Option<u32>,
    light_colour: u32,
}

impl CombatLayer {
    /// Blood or sparks in the air, a splat still spreading, the camera's shake or the flash fading.
    pub fn animating(&self) -> bool {
        !self.drops.is_empty()
            || !self.sparks.is_empty()
            || self.trauma > 1e-3
            || self.punch > 1e-3
            || self.light_amount > 1e-2
            || self.splats.iter().any(|s| s.age < s.grow)
    }

    pub fn new(gpu: &Gpu) -> Self {
        let shared = ParticleShared::new(gpu);
        let drops_batch = ParticleBatch::new(gpu, &shared, "fs_flat", Blend::Opaque, true);
        let sparks_batch = ParticleBatch::new(gpu, &shared, "fs_flat", Blend::Additive, false);
        let splats_batch = ParticleBatch::new(gpu, &shared, "fs_splat", Blend::Alpha, false);
        sparks_batch.colour(gpu, 0xffe6b0, 1.0);
        CombatLayer {
            settings: CombatSettings { blood: 0x8a0f0f, gore: 1.0, shake: 0.4, hit_stop: 0.07, flash: 1.0 },
            shared,
            drops_batch,
            sparks_batch,
            splats_batch,
            drops: Vec::new(),
            sparks: Vec::new(),
            splats: Vec::new(),
            next_splat: 0,
            trauma: 0.0,
            punch: 0.0,
            light_amount: 0.0,
            light_at: Vec3::ZERO,
            time: 0.0,
            rng: Rng::new(0x5eed_1234),
            colour_set: None,
            light_colour: BLOW_LIGHT,
        }
    }

    pub fn prepare(&mut self, gpu: &Gpu, samples: u32) {
        self.drops_batch.prepare(gpu, &self.shared, samples);
        self.sparks_batch.prepare(gpu, &self.shared, samples);
        self.splats_batch.prepare(gpu, &self.shared, samples);
    }

    pub fn configure(&mut self, settings: CombatSettings) {
        self.settings = settings;
    }

    /// Spill blood and sparks at `at`, away from the attacker at `from`, flash a light and shake the
    /// camera; a blow of an element throws its sparks too and flashes its colour. Returns how many
    /// seconds the actors stop.
    pub fn impact(&mut self, kind: ImpactKind, element: Element, at: (i32, i32), from: Option<(i32, i32)>, floor: &dyn Fn(i32, i32) -> bool) -> f64 {
        let s = spec(kind);
        let CombatSettings { gore, flash, shake, hit_stop, .. } = self.settings;
        let origin = Vec3::new(at.0 as f32 + 0.5, IMPACT_HEIGHT, at.1 as f32 + 0.5);
        let away = match from {
            Some(f) => Vec3::new((at.0 - f.0) as f32, 0.0, (at.1 - f.1) as f32),
            None => Vec3::new(self.rng.range(-1.0, 1.0), 0.0, self.rng.range(-1.0, 1.0)),
        }
        .normalize_or_zero();
        for _ in 0..(s.drops * gore).round() as usize {
            let mut v = away * (self.rng.range(0.4, 1.0) * s.drop_speed);
            v.x += self.rng.range(-1.0, 1.0);
            v.z += self.rng.range(-1.0, 1.0);
            v.y = self.rng.range(0.8, 2.6);
            if self.drops.len() < MAX_DROPS {
                let size = self.rng.range(0.035, 0.075);
                self.drops.push(Particle { position: origin, velocity: v, age: 0.0, life: f32::INFINITY, size, tint: 0, gravity: GRAVITY });
            }
        }
        for _ in 0..(s.sparks * flash.min(1.0)).round() as usize {
            let mut v =
                Vec3::new(self.rng.range(-1.0, 1.0), self.rng.range(-0.2, 1.0), self.rng.range(-1.0, 1.0)).normalize_or_zero() * self.rng.range(2.5, 5.5);
            v -= away * 1.5;
            if self.sparks.len() < MAX_SPARKS {
                let (life, size) = (self.rng.range(0.12, 0.28), self.rng.range(0.02, 0.04));
                self.sparks.push(Particle { position: origin, velocity: v, age: 0.0, life, size, tint: 0, gravity: SPARK_GRAVITY });
            }
        }
        if s.pool > 0.0 && gore > 0.0 && floor(at.0, at.1) {
            self.splat(origin.x, origin.z, s.pool * gore.min(1.5), POOL_GROW_SECONDS);
        }
        self.trauma = (self.trauma + s.trauma * shake).min(1.0);
        self.punch = (self.punch + s.punch * shake).min(1.0);
        self.light_amount = s.light * flash;
        self.light_at = Vec3::new(origin.x, IMPACT_HEIGHT + 0.3, origin.z);
        self.light_colour = BLOW_LIGHT;
        if let Some(tint) = element_colour(element) {
            self.element_sparks(element, tint, origin, (ELEMENT_SPARKS * flash.min(1.0)).round() as usize);
            self.light_colour = tint;
            self.light_amount = self.light_amount.max(flash);
        }
        (hit_stop * s.stop) as f64
    }

    /// An element's sparks out of a blow at `origin`, each moving as its stuff does: a flame's
    /// rise, frost's slow fall, lightning's short darts, poison's and acid's drips, magic's drift.
    fn element_sparks(&mut self, element: Element, tint: u32, origin: Vec3, count: usize) {
        let count = if element == Element::Electric { count * 3 / 2 } else { count };
        for _ in 0..count {
            let r = &mut self.rng;
            let around = Vec3::new(r.range(-1.0, 1.0), 0.0, r.range(-1.0, 1.0)).normalize_or_zero();
            let (velocity, life, size, gravity) = match element {
                Element::Fire => (around * r.range(0.6, 1.8) + Vec3::Y * r.range(1.2, 3.0), r.range(0.35, 0.7), r.range(0.05, 0.09), -2.5),
                Element::Cold => (around * r.range(0.5, 1.6) + Vec3::Y * r.range(0.4, 1.8), r.range(0.5, 0.9), r.range(0.05, 0.08), 5.0),
                Element::Electric => (
                    Vec3::new(r.range(-1.0, 1.0), r.range(-0.6, 1.0), r.range(-1.0, 1.0)).normalize_or_zero() * r.range(4.0, 7.5),
                    r.range(0.07, 0.16),
                    r.range(0.015, 0.03),
                    0.0,
                ),
                Element::Poison | Element::Acid => (around * r.range(0.4, 1.2) + Vec3::Y * r.range(1.0, 2.4), r.range(0.5, 0.9), r.range(0.05, 0.09), 9.0),
                _ => (around * r.range(0.3, 1.0) + Vec3::Y * r.range(0.6, 1.6), r.range(0.6, 1.0), r.range(0.045, 0.075), -1.0),
            };
            if self.sparks.len() < MAX_SPARKS {
                self.sparks.push(Particle { position: origin, velocity, age: 0.0, life, size, tint, gravity });
            }
        }
    }

    /// A blow turned on a shield at `at`: gold sparks back at the attacker on `from`, a small jolt,
    /// no blood. Returns how many seconds the actors stop.
    pub fn block(&mut self, at: (i32, i32), from: Option<(i32, i32)>) -> f64 {
        let CombatSettings { flash, shake, hit_stop, .. } = self.settings;
        let origin = Vec3::new(at.0 as f32 + 0.5, IMPACT_HEIGHT + 0.1, at.1 as f32 + 0.5);
        let back = match from {
            Some(f) => Vec3::new((f.0 - at.0) as f32, 0.0, (f.1 - at.1) as f32).normalize_or_zero(),
            None => Vec3::ZERO,
        };
        for _ in 0..(BLOCK_SPARKS * flash.min(1.0)).round() as usize {
            let r = &mut self.rng;
            let velocity = (back * r.range(2.0, 4.0) + Vec3::new(r.range(-1.5, 1.5), r.range(0.5, 2.5), r.range(-1.5, 1.5))) * r.range(0.8, 1.2);
            let (life, size) = (r.range(0.15, 0.35), r.range(0.035, 0.055));
            if self.sparks.len() < MAX_SPARKS {
                self.sparks.push(Particle { position: origin, velocity, age: 0.0, life, size, tint: BLOCK_COLOUR, gravity: GRAVITY });
            }
        }
        self.trauma = (self.trauma + 0.15 * shake).min(1.0);
        self.light_amount = 0.6 * flash;
        self.light_at = Vec3::new(origin.x, IMPACT_HEIGHT + 0.3, origin.z);
        self.light_colour = BLOCK_COLOUR;
        (hit_stop * 0.5) as f64
    }

    /// A spell's mark on whoever stands on `at`: motes around them that rise for a heal or a
    /// haste, sink for a slow or a sleep, and burst out for a blink, with a glow of their colour.
    pub fn glow(&mut self, glow: Glow, at: (i32, i32)) {
        let flash = self.settings.flash;
        let tint = glow_colour(glow);
        let centre = Vec3::new(at.0 as f32 + 0.5, 0.0, at.1 as f32 + 0.5);
        for i in 0..GLOW_MOTES {
            let r = &mut self.rng;
            let angle = i as f32 / GLOW_MOTES as f32 * std::f32::consts::TAU + r.range(-0.2, 0.2);
            let ring = Vec3::new(angle.cos(), 0.0, angle.sin());
            let (position, velocity, life, gravity) = match glow {
                Glow::Heal => (centre + ring * r.range(0.2, 0.4) + Vec3::Y * r.range(0.05, 0.5), Vec3::Y * r.range(0.4, 0.9), r.range(0.8, 1.3), -0.6),
                Glow::Buff => {
                    (centre + ring * r.range(0.25, 0.4) + Vec3::Y * r.range(0.0, 0.3), ring * 0.3 + Vec3::Y * r.range(1.2, 2.2), r.range(0.5, 0.8), -1.5)
                }
                Glow::Debuff => (centre + ring * r.range(0.15, 0.35) + Vec3::Y * r.range(0.9, 1.3), Vec3::Y * -r.range(0.2, 0.5), r.range(0.8, 1.2), 0.6),
                Glow::Blink => (centre + Vec3::Y * r.range(0.2, 0.8), ring * r.range(2.0, 3.5), r.range(0.25, 0.45), 0.0),
            };
            let size = r.range(0.045, 0.075);
            if self.sparks.len() < MAX_SPARKS {
                self.sparks.push(Particle { position, velocity, age: 0.0, life, size, tint, gravity });
            }
        }
        self.light_amount = self.light_amount.max(0.7 * flash);
        self.light_at = centre + Vec3::Y * (IMPACT_HEIGHT + 0.3);
        self.light_colour = tint;
    }

    fn splat(&mut self, x: f32, z: f32, size: f32, grow: f32) {
        let splat = Splat { x, z, size, angle: self.rng.range(0.0, std::f32::consts::TAU), age: 0.0, grow };
        if self.splats.len() < MAX_SPLATS {
            self.splats.push(splat);
        } else {
            self.splats[self.next_splat] = splat;
        }
        self.next_splat = (self.next_splat + 1) % MAX_SPLATS;
    }

    /// Move the blood and the sparks on, every particle facing the camera.
    pub fn update(&mut self, gpu: &Gpu, dt: f32, right: Vec3, up: Vec3, floor: &dyn Fn(i32, i32) -> bool) {
        if self.colour_set != Some(self.settings.blood) {
            self.colour_set = Some(self.settings.blood);
            self.drops_batch.colour(gpu, self.settings.blood, 1.0);
            self.splats_batch.colour(gpu, self.settings.blood, 0.7);
        }
        self.time += dt;
        self.trauma = (self.trauma - TRAUMA_DECAY * dt).max(0.0);
        self.punch *= (-PUNCH_DECAY * dt).exp();
        self.light_amount *= (-LIGHT_DECAY * dt).exp();
        let mut landed = Vec::new();
        for d in &mut self.drops {
            d.velocity.y -= GRAVITY * dt;
            d.position += d.velocity * dt;
            if d.position.y > 0.0 {
                continue;
            }
            d.age = d.life;
            if floor(d.position.x.floor() as i32, d.position.z.floor() as i32) {
                landed.push((d.position.x, d.position.z, d.size * DROP_SPLAT_SCALE));
            }
        }
        for (x, z, size) in landed {
            self.splat(x, z, size, DROP_GROW_SECONDS);
        }
        for s in &mut self.sparks {
            s.age += dt;
            s.velocity.y -= s.gravity * dt;
            s.velocity *= (-3.0 * dt).exp();
            s.position += s.velocity * dt;
        }
        self.drops.retain(|p| p.age < p.life);
        self.sparks.retain(|p| p.age < p.life);
        let forward = right.cross(up);
        let facing = Quat::from_mat3(&glam::Mat3::from_cols(right, up, -forward));
        self.drops_batch.set(gpu, &streaks(&self.drops, facing, right, up, 1.0));
        self.sparks_batch.set(gpu, &streaks(&self.sparks, facing, right, up, 2.5));
        let mut splats = Vec::with_capacity(self.splats.len());
        for s in &mut self.splats {
            if s.age < s.grow {
                s.age += dt;
            }
            let grown = s.size * (s.age / s.grow).min(1.0).sqrt();
            let m =
                Mat4::from_scale_rotation_translation(Vec3::new(grown, 1.0, grown * 0.8), Quat::from_rotation_y(s.angle), Vec3::new(s.x, SPLAT_HEIGHT, s.z))
                    * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            splats.push(Instance::new(m, 1.0));
        }
        self.splats_batch.set(gpu, &splats);
    }

    /// How far the camera moves and turns now.
    pub fn shake(&self) -> Shake {
        let amount = self.trauma * self.trauma;
        let t = self.time * SHAKE_FREQUENCY;
        Shake {
            x: amount * SHAKE_CELLS * (t.sin() * 0.6 + (t * 2.3 + 1.7).sin() * 0.4),
            y: amount * SHAKE_CELLS * ((t * 1.3 + 0.5).sin() * 0.6 + (t * 2.9 + 4.1).sin() * 0.4),
            roll: amount * SHAKE_ROLL * (t * 0.9 + 2.2).sin(),
            zoom: 1.0 + self.punch * PUNCH_ZOOM,
        }
    }

    /// The flash of a hit as a light: where, and how bright.
    pub fn light(&self) -> Option<(Vec3, f32, u32)> {
        let intensity = self.light_amount * LIGHT_INTENSITY;
        (intensity > 1e-3).then_some((self.light_at, intensity, self.light_colour))
    }

    pub fn clear(&mut self) {
        self.drops.clear();
        self.sparks.clear();
        self.splats.clear();
        self.next_splat = 0;
    }

    pub fn draw_opaque(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        self.drops_batch.draw(pass, frame, &self.shared);
    }

    pub fn draw_sparks(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        self.sparks_batch.draw(pass, frame, &self.shared);
    }

    pub fn draw_splats(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) {
        self.splats_batch.draw(pass, frame, &self.shared);
    }
}

/// Every particle a small square facing the camera, stretched along the way it moves on the screen.
fn streaks(list: &[Particle], facing: Quat, right: Vec3, up: Vec3, stretch: f32) -> Vec<Instance> {
    list.iter()
        .map(|p| {
            let across = p.velocity.dot(right);
            let along = p.velocity.dot(up);
            let fade = if p.life.is_finite() { 1.0 - p.age / p.life } else { 1.0 };
            let rotation = facing * Quat::from_rotation_z(along.atan2(across));
            let size = p.size * fade;
            let m = Mat4::from_scale_rotation_translation(
                Vec3::new(size + (across * across + along * along).sqrt() * STREAK * stretch, size, 1.0),
                rotation,
                p.position,
            );
            Instance::tinted(m, 1.0, p.tint)
        })
        .collect()
}
