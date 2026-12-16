//! Rigs and animations, as glTF files carry them: a tree of nodes, some of them joints a
//! mesh is skinned to, and animations that move nodes over time. `pose` gives the joint
//! matrices for a moment of an animation: what the renderer multiplies each vertex by,
//! weighted by its joints. `blend` gives them part of the way from one clip's moment to
//! another's, and an `Animator` plays a model's clips one after another (round and round,
//! once, or as far as the model goes), each fading into the next.

use glam::{Mat4, Quat, Vec3};

/// A node's place under its parent, at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub parent: Option<usize>,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// A model's skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    /// every node of the file
    pub nodes: Vec<Node>,
    /// the joints a mesh's vertices name, in the skin's order: (node, inverse bind matrix)
    pub joints: Vec<(usize, Mat4)>,
    /// the nodes, parents before children
    pub order: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Translation,
    Rotation,
    Scale,
}

/// One node's property over time: keyframes at `times`, their values (a vec3 padded, or
/// a quaternion), stepped or blended between.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub node: usize,
    pub path: Path,
    pub times: Vec<f32>,
    pub values: Vec<[f32; 4]>,
    pub step: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub name: String,
    /// seconds
    pub duration: f32,
    pub channels: Vec<Channel>,
}

impl Channel {
    /// The value at `t` seconds (the first before the start, the last past the end).
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let n = self.times.len().min(self.values.len());
        if n == 0 {
            return [0.0; 4];
        }
        if t <= self.times[0] || n == 1 {
            return self.values[0];
        }
        if t >= self.times[n - 1] {
            return self.values[n - 1];
        }
        let i = self.times[..n].partition_point(|&k| k <= t) - 1;
        let (t0, t1) = (self.times[i], self.times[i + 1]);
        let (a, b) = (self.values[i], self.values[i + 1]);
        if self.step || t1 <= t0 {
            return a;
        }
        let k = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
        match self.path {
            Path::Rotation => Quat::from_array(a).normalize().slerp(Quat::from_array(b).normalize(), k).to_array(),
            _ => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, 0.0],
        }
    }
}

/// A node's place under its parent: its translation, rotation and scale.
pub type Local = (Vec3, Quat, Vec3);

/// A clip at a moment: the animation (none: the rig at rest), how far into it (seconds), and
/// whether it goes round (else it holds its first frame before it and its last after it: a
/// clip played once).
#[derive(Clone, Copy, Debug)]
pub struct At<'a> {
    pub animation: Option<&'a Animation>,
    pub t: f32,
    pub looping: bool,
}

/// The rig's nodes at rest, moved by a clip at its moment.
pub fn locals(rig: &Rig, at: At) -> Vec<Local> {
    let mut local: Vec<Local> = rig.nodes.iter().map(|n| (n.translation, n.rotation, n.scale)).collect();
    let Some(a) = at.animation else { return local };
    let t = match (a.duration > 0.0, at.looping) {
        (false, _) => 0.0,
        (true, true) => at.t.rem_euclid(a.duration),
        (true, false) => at.t.clamp(0.0, a.duration),
    };
    for ch in &a.channels {
        let Some(l) = local.get_mut(ch.node) else { continue };
        let v = ch.sample(t);
        match ch.path {
            Path::Translation => l.0 = Vec3::new(v[0], v[1], v[2]),
            Path::Rotation => l.1 = Quat::from_array(v).normalize(),
            Path::Scale => l.2 = Vec3::new(v[0], v[1], v[2]),
        }
    }
    local
}

/// `a` moved `k` of the way to `b` (0: as it is, 1: `b`), node by node: translations and
/// scales along the straight line, rotations round the shorter way.
pub fn mix(a: &mut [Local], b: &[Local], k: f32) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = (x.0.lerp(y.0, k), x.1.slerp(y.1, k).normalize(), x.2.lerp(y.2, k));
    }
}

/// The joint matrices of the rig with its nodes placed so: each joint's global transform
/// times its inverse bind matrix.
pub fn joints(rig: &Rig, local: &[Local]) -> Vec<Mat4> {
    let mut global = vec![Mat4::IDENTITY; rig.nodes.len()];
    for &i in &rig.order {
        let (t, r, s) = local[i];
        let m = Mat4::from_scale_rotation_translation(s, r, t);
        global[i] = match rig.nodes[i].parent {
            Some(p) => global[p] * m,
            None => m,
        };
    }
    rig.joints.iter().map(|&(node, ibm)| global.get(node).copied().unwrap_or(Mat4::IDENTITY) * ibm).collect()
}

/// The joint matrices of a pose: the rig at rest, moved by `animation` at `t` seconds
/// (looping). Each is the joint's global transform times its inverse bind matrix.
pub fn pose(rig: &Rig, animation: Option<&Animation>, t: f32) -> Vec<Mat4> {
    joints(rig, &locals(rig, At { animation, t, looping: true }))
}

/// The joint matrices `k` of the way from one clip's moment to another's (0: `from`'s pose,
/// 1: `to`'s): mixed node by node under their parents, so a limb swings from one pose to the
/// other rather than cutting across.
pub fn blend(rig: &Rig, from: At, to: At, k: f32) -> Vec<Mat4> {
    if k >= 1.0 {
        return joints(rig, &locals(rig, to));
    }
    let mut local = locals(rig, from);
    if k > 0.0 {
        mix(&mut local, &locals(rig, to), k);
    }
    joints(rig, &local)
}

/// The animation to play when nothing says which: one called "idle", else the first.
pub fn idle_of(animations: &[Animation]) -> Option<&Animation> {
    animations.iter().find(|a| a.name.eq_ignore_ascii_case("idle")).or(animations.first())
}

/// How a clip plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Play {
    /// round and round by the clock, `rate` times as fast as it was made
    Loop(f32),
    /// once by the clock, `rate` times as fast as it was made, then held on its last frame
    Once(f32),
    /// round and round as far as its model goes: once round every `per` cells (a walk's two
    /// strides), still while it stands, so its feet keep to the ground at any pace
    Along(f32),
}

impl Play {
    /// Whether it goes round (all but a clip played once).
    pub fn looping(self) -> bool {
        !matches!(self, Play::Once(_))
    }
}

/// Seconds a change of clip takes: the pose before fades into the next clip's over them.
pub const FADE_S: f32 = 0.12;

/// Clips at most on an animator at once, the one playing and those still fading out under
/// it (changes quicker than a fade, one after another: a change every quarter of a fade keeps
/// five); past them the oldest goes, and the pose jumps a little.
const LAYERS: usize = 6;

/// A clip on an animator: its name, how it plays, how long it lasts (seconds, as made: its
/// animation's duration when the model has it) and how far into it it is (seconds, as made).
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub clip: String,
    pub play: Play,
    pub length: f32,
    pub t: f32,
}

impl Playing {
    /// `dt` seconds on, its model `moved` cells further.
    fn advance(&mut self, dt: f32, moved: f32) {
        self.t += match self.play {
            Play::Loop(rate) | Play::Once(rate) => dt * rate,
            Play::Along(per) if per > 0.0 => moved / per * self.length,
            Play::Along(_) => 0.0,
        };
        if !self.play.looping() {
            self.t = self.t.min(self.length);
        } else if self.length > 0.0 {
            // (round again: the time stays small, so as precise hours on)
            self.t = self.t.rem_euclid(self.length);
        }
    }

    /// Whether it's played once and over (held on its last frame).
    pub fn done(&self) -> bool {
        !self.play.looping() && self.t >= self.length
    }

    /// Its moment, its animation found among a model's by name; one the model lacks plays its
    /// idle (`idle_of`) as far through as this clip is through itself.
    fn at<'a>(&self, animations: &'a [Animation]) -> At<'a> {
        let looping = self.play.looping();
        if let Some(a) = animations.iter().find(|a| a.name == self.clip) {
            return At { animation: Some(a), t: self.t, looping };
        }
        let idle = idle_of(animations);
        let k = if self.length > 0.0 { self.t / self.length } else { 0.0 };
        At { animation: idle, t: k * idle.map_or(0.0, |a| a.duration), looping }
    }
}

/// A rigged model's clips over time, one after another: the clip playing over the ones
/// before it, each fading out under the next over `FADE_S`, so the model never jumps from one
/// pose to another (even when the clips change quicker than that).
#[derive(Clone, Debug, PartialEq)]
pub struct Animator {
    /// the clips, oldest first, the last playing: each over those before it as far as its fade
    /// has come (0 to 1), the first whole
    layers: Vec<(Playing, f32)>,
}

impl Animator {
    pub fn new(clip: &str, play: Play, length: f32) -> Animator {
        Animator { layers: vec![(Playing { clip: clip.to_string(), play, length, t: 0.0 }, 1.0)] }
    }

    /// The clip playing.
    pub fn playing(&self) -> &Playing {
        &self.layers.last().expect("an animator plays a clip").0
    }

    /// The clip playing, by name.
    pub fn clip(&self) -> &str {
        &self.playing().clip
    }

    /// Whether the clip playing is played once and over.
    pub fn done(&self) -> bool {
        self.playing().done()
    }

    /// Whether a clip is fading out under the one playing.
    pub fn fading(&self) -> bool {
        self.layers.len() > 1
    }

    /// Plays `clip` from now on (`length`: how long it lasts, as made): the one playing fades
    /// out. The clip playing already goes on where it is, only its play changed (a faster run).
    pub fn play(&mut self, clip: &str, play: Play, length: f32) {
        if self.clip() == clip {
            let now = &mut self.layers.last_mut().expect("an animator plays a clip").0;
            (now.play, now.length) = (play, length);
        } else {
            self.start(clip, play, length);
        }
    }

    /// Plays `clip` from its start, even the one playing (a second jump): the pose before
    /// fades out. A clip going by the distance taking over from another (a walk becoming a run)
    /// starts as far round as that one was, so the feet carry on (both rounds starting on the
    /// same foot).
    pub fn start(&mut self, clip: &str, play: Play, length: f32) {
        let was = self.playing();
        let t = match (was.play, play) {
            (Play::Along(_), Play::Along(_)) if was.clip != clip && was.length > 0.0 => (was.t / was.length).fract() * length,
            _ => 0.0,
        };
        self.layers.push((Playing { clip: clip.to_string(), play, length, t }, 0.0));
        if self.layers.len() > LAYERS {
            self.layers.remove(0);
            self.layers[0].1 = 1.0;
        }
    }

    /// A frame on: `dt` seconds later, its model `moved` cells further along the ground. The
    /// clips fading out go on as they were playing, under the newer ones.
    pub fn advance(&mut self, dt: f32, moved: f32) {
        for (i, (p, fade)) in self.layers.iter_mut().enumerate() {
            p.advance(dt, moved);
            if i > 0 {
                *fade = (*fade + dt / FADE_S).min(1.0);
            }
        }
        // what a clip has faded in over all of is gone
        if let Some(i) = self.layers.iter().rposition(|(_, fade)| *fade >= 1.0) {
            self.layers.drain(..i);
        }
    }

    /// The joint matrices now, the clips found among `animations` by name (one the model lacks
    /// plays its idle).
    pub fn pose(&self, rig: &Rig, animations: &[Animation]) -> Vec<Mat4> {
        let ((first, _), rest) = self.layers.split_first().expect("an animator plays a clip");
        let mut local = locals(rig, first.at(animations));
        for (p, fade) in rest {
            // (eased in and out: no kick at either end of the fade)
            let k = fade.clamp(0.0, 1.0);
            mix(&mut local, &locals(rig, p.at(animations)), k * k * (3.0 - 2.0 * k));
        }
        joints(rig, &local)
    }
}

/// A point moved by its joints' matrices, weighted.
pub fn skin_point(p: Vec3, joints: [u16; 4], weights: [f32; 4], pose: &[Mat4]) -> Vec3 {
    let mut out = Vec3::ZERO;
    let mut total = 0.0;
    for k in 0..4 {
        let w = weights[k];
        if w <= 0.0 {
            continue;
        }
        let m = pose.get(joints[k] as usize).copied().unwrap_or(Mat4::IDENTITY);
        out += m.transform_point3(p) * w;
        total += w;
    }
    if total > 0.0 { out / total } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arm of two bones: the root at the origin, the elbow a unit up it.
    fn arm() -> Rig {
        Rig {
            nodes: vec![
                Node { parent: None, translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE },
                Node { parent: Some(0), translation: Vec3::Y, rotation: Quat::IDENTITY, scale: Vec3::ONE },
            ],
            joints: vec![(0, Mat4::IDENTITY), (1, Mat4::from_translation(-Vec3::Y))],
            order: vec![0, 1],
        }
    }

    #[test]
    fn a_rest_pose_moves_nothing() {
        let p = pose(&arm(), None, 0.0);
        let tip = skin_point(Vec3::new(0.0, 2.0, 0.0), [1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], &p);
        assert!((tip - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5, "{tip:?}");
    }

    #[test]
    fn a_bend_at_the_elbow_swings_the_tip() {
        let bend = Animation {
            name: "bend".into(),
            duration: 2.0,
            channels: vec![Channel {
                node: 1,
                path: Path::Rotation,
                times: vec![0.0, 1.0, 2.0],
                values: vec![Quat::IDENTITY.to_array(), Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(), Quat::IDENTITY.to_array()],
                step: false,
            }],
        };
        let p = pose(&arm(), Some(&bend), 1.0);
        // a point a unit above the elbow swings to a unit left of it
        let tip = skin_point(Vec3::new(0.0, 2.0, 0.0), [1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], &p);
        assert!((tip - Vec3::new(-1.0, 1.0, 0.0)).length() < 1e-4, "{tip:?}");
        // half way there at half a second; back at rest when it loops round
        let half = skin_point(Vec3::new(0.0, 2.0, 0.0), [1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], &pose(&arm(), Some(&bend), 0.5));
        let r = std::f32::consts::FRAC_1_SQRT_2;
        assert!((half.x + r).abs() < 1e-3 && (half.y - (1.0 + r)).abs() < 1e-3, "{half:?}");
        let again = skin_point(Vec3::new(0.0, 2.0, 0.0), [1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], &pose(&arm(), Some(&bend), 4.0));
        assert!((again - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-4, "{again:?}");
        // the root is unmoved
        let base = skin_point(Vec3::new(0.0, 0.5, 0.0), [0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], &p);
        assert!((base - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-5);
    }

    /// The arm's tip, a unit above the elbow, as a pose moves it.
    fn tip(p: &[Mat4]) -> Vec3 {
        skin_point(Vec3::new(0.0, 2.0, 0.0), [1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0], p)
    }

    /// A clip holding the elbow turned `angle` round z (one key: a pose held).
    fn held(name: &str, angle: f32) -> Animation {
        Animation { name: name.into(), duration: 0.0, channels: vec![Channel { node: 1, path: Path::Rotation, times: vec![0.0], values: vec![Quat::from_rotation_z(angle).to_array()], step: false }] }
    }

    /// A clip turning the elbow a quarter round z over a second.
    fn raise() -> Animation {
        let q = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        Animation { name: "raise".into(), duration: 1.0, channels: vec![Channel { node: 1, path: Path::Rotation, times: vec![0.0, 1.0], values: vec![Quat::IDENTITY.to_array(), q], step: false }] }
    }

    /// The tip where the elbow is turned `angle` round z: a unit from it, swung left.
    fn swung(angle: f32) -> Vec3 {
        Vec3::new(-angle.sin(), 1.0 + angle.cos(), 0.0)
    }

    const QUARTER: f32 = std::f32::consts::FRAC_PI_2;

    #[test]
    fn a_blend_swings_from_one_clip_s_pose_to_the_other_s() {
        let (straight, bent) = (held("straight", 0.0), held("bent", QUARTER));
        let at = |a| At { animation: Some(a), t: 0.0, looping: true };
        let blended = |k: f32| tip(&blend(&arm(), at(&straight), at(&bent), k));
        assert!((blended(0.0) - swung(0.0)).length() < 1e-5, "{:?}", blended(0.0));
        assert!((blended(1.0) - swung(QUARTER)).length() < 1e-5, "{:?}", blended(1.0));
        // half way: the elbow turned half as far, the tip still a unit from it (round the
        // joint, not across: the points' halfway would be nearer)
        let half = blended(0.5);
        assert!((half - swung(QUARTER * 0.5)).length() < 1e-4, "{half:?}");
        assert!(((half - Vec3::Y).length() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_clip_played_once_holds_its_ends_and_a_loop_goes_round() {
        let raise = raise();
        let once = |t: f32| tip(&joints(&arm(), &locals(&arm(), At { animation: Some(&raise), t, looping: false })));
        assert!((once(0.5) - swung(QUARTER * 0.5)).length() < 1e-4, "{:?}", once(0.5));
        assert!((once(1.0) - swung(QUARTER)).length() < 1e-4);
        assert!((once(3.0) - swung(QUARTER)).length() < 1e-4, "held on its last frame: {:?}", once(3.0));
        assert!((once(-1.0) - swung(0.0)).length() < 1e-4, "on its first before it");
        let round = tip(&pose(&arm(), Some(&raise), 1.5));
        assert!((round - swung(QUARTER * 0.5)).length() < 1e-4, "looping: round again: {round:?}");
    }

    #[test]
    fn an_animator_fades_from_clip_to_clip() {
        let clips = vec![held("straight", 0.0), held("bent", QUARTER)];
        let mut a = Animator::new("straight", Play::Loop(1.0), 1.0);
        let at = |a: &Animator| tip(&a.pose(&arm(), &clips));
        assert!((at(&a) - swung(0.0)).length() < 1e-5);
        a.play("bent", Play::Loop(1.0), 1.0);
        assert_eq!(a.clip(), "bent");
        assert!(a.fading() && (at(&a) - swung(0.0)).length() < 1e-5, "as it was the moment it changes");
        a.advance(FADE_S * 0.5, 0.0);
        assert!((at(&a) - swung(QUARTER * 0.5)).length() < 1e-4, "half way through the fade: {:?}", at(&a));
        a.advance(FADE_S * 0.6, 0.0);
        assert!(!a.fading() && (at(&a) - swung(QUARTER)).length() < 1e-5, "the fade over");
        // the same clip again goes on (no fade); started again, it fades in from its pose
        a.play("bent", Play::Loop(2.0), 1.0);
        assert!(!a.fading() && a.playing().play == Play::Loop(2.0));
        a.start("bent", Play::Loop(1.0), 1.0);
        assert!(a.fading() && a.playing().t == 0.0);
    }

    /// Changes quicker than a fade: the pose never jumps, whatever clips come and go.
    #[test]
    fn a_change_in_the_middle_of_a_fade_starts_from_the_pose_there() {
        let clips = vec![held("straight", 0.0), held("bent", QUARTER), held("back", -QUARTER)];
        let mut a = Animator::new("straight", Play::Loop(1.0), 1.0);
        let at = |a: &Animator| tip(&a.pose(&arm(), &clips));
        a.play("bent", Play::Loop(1.0), 1.0);
        a.advance(FADE_S * 0.5, 0.0);
        let before = at(&a);
        a.play("straight", Play::Loop(1.0), 1.0);
        assert!((at(&a) - before).length() < 1e-5, "{before:?} -> {:?}", at(&a));
        // a change every quarter of a fade: each from the pose there
        for (i, clip) in ["back", "bent", "straight", "back", "bent", "straight", "back", "bent", "back"].into_iter().enumerate() {
            a.advance(FADE_S * 0.25, 0.0);
            let moved = at(&a);
            a.play(clip, Play::Loop(1.0), 1.0);
            assert!((at(&a) - moved).length() < 1e-5, "change {i}: {moved:?} -> {:?}", at(&a));
            assert!(a.layers.len() <= 5, "{} clips", a.layers.len());
        }
        a.advance(FADE_S, 0.0);
        assert!(!a.fading() && (at(&a) - swung(-QUARTER)).length() < 1e-5, "{:?}", at(&a));
        // a change every frame: no more clips than LAYERS, the arm in one piece
        for i in 0..40 {
            a.play(["straight", "bent", "back"][i % 3], Play::Loop(1.0), 1.0);
            a.advance(0.001, 0.0);
            assert!(a.layers.len() <= LAYERS && ((at(&a) - Vec3::Y).length() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn a_clip_by_the_distance_goes_round_as_far_as_the_model_goes() {
        let mut a = Animator::new("walk", Play::Along(2.0), 0.42);
        a.advance(1.0, 0.0);
        assert_eq!(a.playing().t, 0.0, "standing: no further round, whatever the clock");
        a.advance(0.016, 1.0);
        assert!((a.playing().t - 0.21).abs() < 1e-5, "a cell: half a round (a stride of two)");
        // a run taking over starts as far round, so the feet carry on
        a.play("run", Play::Along(2.0), 0.24);
        assert!((a.playing().t - 0.12).abs() < 1e-5, "{}", a.playing().t);
        a.advance(0.016, 1.5);
        assert!((a.playing().t - 0.06).abs() < 1e-4, "round again past its length: {}", a.playing().t);
        // a clip by the clock starts from its start
        a.play("idle", Play::Loop(1.0), 2.0);
        assert_eq!(a.playing().t, 0.0);
    }

    #[test]
    fn a_clip_played_once_is_done_at_its_end_and_its_rate_says_how_soon() {
        let mut a = Animator::new("idle", Play::Loop(1.0), 2.0);
        a.advance(5.0, 0.0);
        assert!(!a.done(), "a loop is never done");
        a.start("pickup", Play::Once(1.0), 0.9);
        a.advance(0.5, 0.0);
        assert!(!a.done());
        a.advance(0.5, 0.0);
        assert!(a.done() && a.playing().t == 0.9, "held on its last frame: {}", a.playing().t);
        // twice as fast: done in half the time
        a.start("jump_forward", Play::Once(2.0), 0.43);
        a.advance(0.2, 0.0);
        assert!(!a.done());
        a.advance(0.02, 0.0);
        assert!(a.done());
    }

    #[test]
    fn a_clip_the_model_lacks_plays_its_idle_as_far_through() {
        let mut idle = raise();
        idle.name = "idle".into();
        let clips = vec![idle, held("bent", QUARTER)];
        let mut a = Animator::new("swim_under", Play::Loop(1.0), 2.0);
        a.advance(1.0, 0.0);
        // half way through its two seconds: half way through the idle's one
        assert!((tip(&a.pose(&arm(), &clips)) - swung(QUARTER * 0.5)).length() < 1e-4);
        assert_eq!(idle_of(&clips).map(|c| c.name.as_str()), Some("idle"));
        assert_eq!(idle_of(&clips[1..]).map(|c| c.name.as_str()), Some("bent"), "no idle: the first");
        // no animations at all: the rig at rest
        assert!((tip(&a.pose(&arm(), &[])) - swung(0.0)).length() < 1e-5);
    }
}
