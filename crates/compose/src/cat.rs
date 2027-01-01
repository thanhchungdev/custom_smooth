//! A cat that drums on a table, and pushes a mouse around on it. Every paw is painted once for each
//! of its places, and like in a flip book only the right pictures are shown. The arm that reaches
//! for the mouse is alive: it hangs on the shoulder and bends on its way, all in the compositor.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, span, ui_color};
use crate::painter::Painter;
use smooth_motion::Spring;
use smooth_shapes::color::{rgb, Color};
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The size of the whole picture, in units of the interface. It fills its island.
pub const SIZE: (f32, f32) = (112.0, 40.0);
/// How far the mouse goes from its middle.
const REACH: (f32, f32) = (6.5, 1.8);
const LINE: f32 = 1.1;
const INK: u32 = 0x33202e;

/// What the cat wears. It moves the same in all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outfit {
    #[default]
    Plain,
    /// A storm cloud for a hat.
    Thunder,
    /// A mask and a cape.
    Hero,
    Robot,
    /// A hood that leaves only the eyes free.
    Ninja,
}
impl Outfit {
    pub const ALL: [Outfit; 5] = [Outfit::Plain, Outfit::Thunder, Outfit::Hero, Outfit::Robot, Outfit::Ninja];
    fn dyes(self) -> Dyes {
        let plain = Dyes { fur: 0xffffff, limb: 0xffffff, pad: 0xf897a5, hit: 0xc4202f, wall: 0x82566f, light: 0x8f627d, table: 0xdccbd7, mouse: 0x5d4a6e };
        match self {
            Outfit::Plain => plain,
            Outfit::Thunder => Dyes { fur: 0xb9c6dc, limb: 0xb9c6dc, pad: 0xf6d264, hit: 0xf0a818, wall: 0x2f4a63, light: 0x3b5a76, table: 0xcfd8e4, mouse: 0x46607c },
            Outfit::Hero => Dyes { fur: 0xfff3dc, limb: 0xfff3dc, pad: 0x3fae8c, hit: 0xe8743b, wall: 0x5b5f92, light: 0x6a6ea3, table: 0xd8d6ea, mouse: 0x46497a },
            Outfit::Robot => Dyes { fur: 0xc8e2d6, limb: 0xc8e2d6, pad: 0x4a6a62, hit: 0xf08a4b, wall: 0x4b6660, light: 0x587570, table: 0xd3ddd6, mouse: 0x3c524e },
            Outfit::Ninja => Dyes { fur: 0x4d4a86, limb: 0x4d4a86, pad: 0xe58fb4, hit: 0xd8437f, wall: 0x7d9a86, light: 0x8ca995, table: 0xe0e2d2, mouse: 0x5a6f61 },
        }
    }
}
#[derive(Clone, Copy)]
struct Dyes {
    fur: u32,
    /// The paws and the arm.
    limb: u32,
    pad: u32,
    hit: u32,
    wall: u32,
    light: u32,
    table: u32,
    mouse: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paws {
    pub left: bool,
    pub right: bool,
    /// Somebody is typing: the right paw is up between two keys instead of lying on the table.
    pub awake: bool,
    pub grip: bool,
    pub click: bool,
    pub mouse: (f32, f32),
}

/// The pictures, from the back to the front.
const PIECES: [fn(&mut Painter, Outfit); 11] = [body, left_up, right_up, table, left_down, right_down, left_hit, right_hit, mouse, toes, click];
/// Those from here on go with the mouse. The arm lies on the first of them.
const MOVING: usize = 8;

const RIGHT_DOWN: usize = 5;
const TOES: usize = 9;

fn shown(p: &Paws) -> [bool; 11] {
    let down = !p.grip && (p.right || !p.awake);
    [true, !p.left, !p.grip && !down, true, p.left, down, p.left, p.right && !p.grip, true, p.grip, p.click]
}
fn shift(p: &Paws) -> (f32, f32) {
    (p.mouse.0 * REACH.0, p.mouse.1 * REACH.1)
}

// The arm is a row of discs along a curve from the shoulder over an elbow to the paw. Elbow and paw have
// a place while the arm lies on the table, and one for the mouse.
const SHOULDER: (f32, f32) = (57.6, 20.9);
const ELBOW: [(f32, f32); 2] = [(50.0, 23.0), (70.5, 18.6)];
const PAW: [(f32, f32); 2] = [(48.6, 28.8), (79.4, 28.0)];
/// How much the paw sinks with a click.
const PRESS: f32 = 1.3;
const DISCS: usize = 26;
/// A line thinner than this would only be a grey edge.
const HAIR: f32 = 0.2;

/// One disc: how far along it is, its radius, and how thick the line around it is.
fn disc(i: usize) -> (f32, f32, f32) {
    let t = i as f32 / (DISCS - 1) as f32;
    // Slim in the middle, round at the paw. The line begins at nothing, so the arm grows out of the fur.
    let r = 4.1 + 0.5 * t - 0.8 * (std::f32::consts::PI * t).sin();
    let ease = ((t - 0.08) / 0.24).clamp(0.0, 1.0);
    (t, r, LINE * ease * ease * (3.0 - 2.0 * ease))
}
/// How much of the shoulder, the elbow and the paw is in a disc.
fn blend(t: f32) -> [f32; 3] {
    [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t]
}

fn ink(width: f32) -> Option<(f32, Color)> {
    Some((width, rgb(INK)))
}
fn limb(p: &mut Painter, o: Outfit, from: (f32, f32), to: &[[f32; 6]]) {
    p.curve(from, to, Some(rgb(o.dyes().limb)), ink(LINE));
}
fn hits(p: &mut Painter, o: Outfit, lines: [[f32; 4]; 3]) {
    for [x, y, a, b] in lines {
        p.curve((x, y), &[[x, y, a, b, a, b]], None, Some((1.2, rgb(o.dyes().hit))));
    }
}
fn pads(p: &mut Painter, o: Outfit, x: f32, y: f32) {
    let pad = rgb(o.dyes().pad);
    p.fill(rect(x - 1.35, y - 1.2, 2.7, 2.9), 1.3, pad);
    for (dx, dy) in [(-2.5, -1.5), (-0.9, -3.2), (1.5, -2.6)] {
        p.circle(x + dx, y + dy, 0.8, pad);
    }
}

fn body(p: &mut Painter, o: Outfit) {
    let d = o.dyes();
    p.fill(rect(1.0, 1.0, 110.0, 38.0), 19.0, rgb(d.wall));
    // The lighter part of the wall.
    p.curve((8.0, 5.2), &[[45.0, 3.0, 85.0, 8.0, 109.0, 16.5], [106.5, 7.0, 100.0, 1.0, 92.0, 1.0], [70.0, 1.0, 42.0, 1.0, 20.0, 1.0], [15.5, 1.0, 11.0, 2.6, 8.0, 5.2]], Some(rgb(d.light)), None);
    behind(p, o);
    let line = [
        [14.0, 20.0, 16.5, 16.0, 20.4, 13.0],
        [24.0, 9.6, 28.5, 7.2, 32.9, 6.4],
        [34.2, 5.2, 35.4, 3.8, 36.4, 2.6],
        [38.0, 3.8, 39.6, 5.4, 40.6, 7.0],
        [46.5, 8.6, 52.5, 10.6, 57.8, 13.2],
        [60.0, 12.8, 62.4, 12.2, 64.6, 11.2],
        [65.0, 15.0, 64.6, 18.6, 63.0, 21.0],
        [65.0, 24.0, 66.6, 27.4, 67.4, 31.0],
    ];
    p.curve((13.0, 27.0), &line, Some(rgb(d.fur)), ink(LINE));
    worn(p, o);
    for (x, y) in EYES {
        match o {
            Outfit::Robot => p.circle(x, y, 1.7, rgb(0xffc46b)),
            Outfit::Hero => {
                p.circle(x, y, 2.5, rgb(0xffffff));
                p.circle(x - 0.3, y + 0.2, 1.45, rgb(INK));
            }
            _ => p.circle(x, y, 1.55, rgb(INK)),
        }
    }
    let mouth = [[32.6, 19.2, 35.4, 19.7, 36.0, 17.9], [36.0, 20.2, 39.0, 20.8, 39.6, 18.8]];
    match o {
        // Under the hood, and behind the glass.
        Outfit::Ninja | Outfit::Robot => {}
        // Below the mask.
        Outfit::Hero => p.curve((32.3, 19.0), &mouth.map(|[a, b, c, d, e, f]| [a - 0.3, b + 2.0, c - 0.3, d + 2.0, e - 0.3, f + 2.0]), None, ink(1.3)),
        _ => p.curve((32.6, 17.0), &mouth, None, ink(1.5)),
    }
}
const EYES: [(f32, f32); 2] = [(28.8, 16.2), (45.6, 20.6)];

/// What is seen past the cat.
fn behind(p: &mut Painter, o: Outfit) {
    match o {
        Outfit::Plain => {}
        Outfit::Thunder => {
            // Rain and a far flash.
            for (x, y) in [(76.0, 8.0), (83.0, 13.0), (90.0, 7.5), (97.0, 14.5)] {
                p.curve((x, y), &[[x, y, x - 1.6, y + 4.0, x - 1.6, y + 4.0]], None, Some((0.9, rgb(0x86a4bf))));
            }
        }
        Outfit::Hero => {
            let cape = [[70.0, 9.0, 77.0, 16.5, 86.0, 13.0], [85.0, 18.0, 88.0, 22.0, 92.0, 24.0], [90.0, 28.0, 86.0, 31.0, 84.0, 33.0], [76.0, 33.0, 66.0, 33.0, 58.0, 33.0]];
            p.curve((60.0, 13.0), &cape, Some(rgb(0xf0924a)), ink(LINE));
            p.curve((68.0, 18.0), &[[73.0, 21.5, 78.0, 22.0, 81.0, 26.5]], None, Some((0.9, rgb(0xc66a2c))));
        }
        Outfit::Robot => {
            p.curve((51.0, 11.0), &[[51.6, 8.6, 52.4, 7.0, 53.4, 5.4]], None, ink(1.4));
            p.circle(53.8, 4.4, 2.5, rgb(INK));
            p.circle(53.8, 4.4, 1.6, rgb(0xf08a4b));
        }
        Outfit::Ninja => {
            let tails = [
                ((63.0, 17.0), [[69.0, 11.0, 76.0, 16.5, 84.0, 9.5], [84.6, 11.6, 85.6, 13.0, 87.0, 14.0], [79.0, 20.0, 71.0, 17.0, 63.0, 21.0]]),
                ((63.0, 18.5), [[68.0, 18.0, 72.0, 23.6, 80.0, 20.6], [79.8, 22.4, 80.2, 24.0, 81.0, 25.2], [73.0, 27.4, 67.0, 23.6, 63.0, 22.0]]),
            ];
            for (from, to) in tails {
                p.curve(from, &to, Some(rgb(0xd8437f)), ink(LINE));
            }
        }
    }
}
/// What lies on the fur, below the eyes.
fn worn(p: &mut Painter, o: Outfit) {
    match o {
        Outfit::Plain => {}
        Outfit::Thunder => {
            let puffs = [(42.6, 9.4, 3.5), (47.6, 6.6, 4.4), (53.6, 7.8, 4.6), (59.2, 11.6, 3.5), (50.6, 11.0, 3.6), (55.0, 12.2, 3.4)];
            for (grow, dye) in [(LINE, INK), (0.0, 0xeaf0f8)] {
                for (x, y, r) in puffs {
                    p.circle(x, y, r + grow, rgb(dye));
                }
            }
            // The bolt falls out of the cloud.
            let c = |x: f32, y: f32| [x, y, x, y, x, y];
            p.curve((53.6, 12.6), &[c(50.4, 18.0), c(53.2, 18.2), c(51.4, 23.0), c(57.4, 16.6), c(54.6, 16.2), c(57.0, 12.8), c(53.6, 12.6)], Some(rgb(0xffd23e)), ink(0.8));
        }
        Outfit::Hero => {
            // From one edge of the face to the other.
            let mask = [
                [21.0, 11.4, 26.0, 11.4, 31.0, 12.4],
                [34.0, 13.2, 35.6, 14.8, 38.0, 15.4],
                [44.0, 14.8, 51.0, 16.0, 54.0, 17.4],
                [57.4, 17.6, 60.6, 17.4, 63.9, 17.0],
                [63.9, 18.0, 63.6, 19.0, 63.4, 19.8],
                [60.0, 20.4, 56.0, 21.0, 53.0, 21.8],
                [50.4, 25.0, 43.6, 25.4, 41.2, 21.4],
                [39.6, 18.8, 36.6, 17.2, 33.8, 17.8],
                [32.6, 20.6, 26.0, 21.4, 23.6, 18.0],
                [21.6, 16.4, 19.6, 15.8, 16.6, 16.4],
            ];
            p.curve((16.6, 16.4), &mask, Some(rgb(0x3fae8c)), None);
        }
        Outfit::Robot => {
            let glass = [[24.6, 8.6, 47.0, 14.0, 50.4, 16.2], [54.6, 18.6, 53.0, 25.6, 48.0, 25.0], [41.0, 24.6, 30.0, 21.8, 24.4, 20.0], [19.6, 18.2, 20.6, 11.0, 24.6, 11.2]];
            p.curve((24.6, 11.2), &glass, Some(rgb(0x24383a)), ink(LINE));
            // A gleam on the glass, a bolt at the temple.
            p.curve((26.0, 13.0), &[[29.0, 12.6, 32.0, 13.4, 35.0, 14.4]], None, Some((0.8, rgb(0x5d7d7c))));
            p.circle(58.4, 17.4, 1.7, rgb(INK));
            p.circle(58.4, 17.4, 0.9, rgb(0xf08a4b));
        }
        Outfit::Ninja => {
            let slit = [[27.0, 10.4, 48.0, 15.6, 51.0, 17.6], [54.6, 20.0, 52.6, 25.0, 48.0, 24.4], [41.0, 23.8, 30.0, 21.0, 25.0, 19.6], [20.6, 18.0, 21.6, 11.8, 25.4, 12.0]];
            p.curve((25.4, 12.0), &slit, Some(rgb(0xffe9d2)), ink(LINE));
            p.circle(63.6, 19.4, 2.7, rgb(INK));
            p.circle(63.6, 19.4, 1.7, rgb(0xd8437f));
        }
    }
}
fn left_up(p: &mut Painter, o: Outfit) {
    limb(p, o, (12.3, 26.0), &[[11.4, 20.0, 10.6, 10.0, 16.2, 9.8], [21.4, 9.8, 22.4, 14.4, 22.2, 17.4]]);
    pads(p, o, 16.5, 16.0);
}
fn right_up(p: &mut Painter, o: Outfit) {
    limb(p, o, (50.6, 29.0), &[[49.6, 23.0, 49.0, 14.4, 54.8, 14.2], [60.6, 14.2, 61.0, 23.0, 60.4, 30.0]]);
    pads(p, o, 55.2, 20.6);
}
fn table(p: &mut Painter, o: Outfit) {
    let edge = [[30.0, 21.5, 65.0, 27.0, 108.2, 30.0], [104.8, 35.6, 98.8, 39.0, 92.0, 39.0], [70.0, 39.0, 42.0, 39.0, 20.0, 39.0], [9.8, 39.0, 1.6, 31.0, 1.1, 21.5]];
    p.curve((1.1, 21.5), &edge, Some(rgb(o.dyes().table)), None);
}
fn left_down(p: &mut Painter, o: Outfit) {
    limb(p, o, (15.9, 18.8), &[[11.4, 22.4, 9.4, 29.0, 13.8, 30.4], [18.8, 31.6, 21.6, 27.0, 23.4, 22.6]]);
}
fn right_down(p: &mut Painter, o: Outfit) {
    // Its root is part of the body, without a line between them.
    p.curve((52.0, 23.0), &[[52.0, 33.0, 57.0, 28.6, 64.8, 29.2], [66.0, 27.6, 65.4, 25.6, 64.4, 24.6], [60.0, 22.0, 56.0, 22.0, 52.0, 23.0]], Some(rgb(o.dyes().limb)), None);
    limb(p, o, (52.0, 23.0), &[[46.8, 25.0, 43.8, 29.4, 45.2, 31.6], [46.8, 34.2, 51.0, 32.4, 54.0, 30.9], [57.2, 29.4, 61.4, 28.4, 65.2, 29.2]]);
}
fn left_hit(p: &mut Painter, o: Outfit) {
    hits(p, o, [[9.6, 31.0, 6.6, 31.6], [12.6, 33.0, 11.0, 35.6], [16.8, 33.2, 18.6, 36.4]]);
}
fn right_hit(p: &mut Painter, o: Outfit) {
    hits(p, o, [[43.4, 32.8, 38.6, 33.3], [45.4, 34.9, 43.2, 37.4], [49.0, 35.0, 51.6, 37.6]]);
}
fn mouse(p: &mut Painter, o: Outfit) {
    let a = rect(77.0, 26.8, 14.0, 9.6);
    p.fill(a, 4.6, rgb(o.dyes().mouse));
    p.stroke(a, 4.6, LINE, rgb(INK));
    p.fill(rect(86.2, 30.9, 3.2, 1.4), 0.7, rgb(0xe9dfee));
}
fn arm(p: &mut Painter, o: Outfit, paws: &Paws) {
    let (dx, dy) = shift(paws);
    let press = if paws.click { PRESS } else { 0.0 };
    for ink in [true, false] {
        for i in 0..DISCS {
            let (t, r, line) = disc(i);
            if ink && line <= HAIR {
                continue;
            }
            let [a, b, c] = blend(t);
            let x = a * SHOULDER.0 + b * (ELBOW[1].0 + dx / 2.0) + c * (PAW[1].0 + dx);
            let y = a * SHOULDER.1 + b * ELBOW[1].1 + c * (PAW[1].1 + dy + press);
            p.circle(x, y, if ink { r + line } else { r }, rgb(if ink { INK } else { o.dyes().limb }));
        }
    }
}
fn toes(p: &mut Painter, _: Outfit) {
    for [x, y, a, b] in [[81.3, 28.4, 82.7, 30.2], [78.6, 29.4, 79.4, 31.4]] {
        p.curve((x, y), &[[x + 0.7, y + 0.4, a, b - 0.6, a, b]], None, ink(0.8));
    }
}
fn click(p: &mut Painter, o: Outfit) {
    hits(p, o, [[92.4, 27.0, 95.6, 25.2], [93.6, 31.0, 97.2, 31.0], [92.0, 35.0, 94.0, 36.2]]);
}

/// The cat as it is at one moment.
pub fn draw(p: &mut Painter, at: Rect, o: Outfit, paws: &Paws) {
    let (dx, dy) = shift(paws);
    for (i, (piece, on)) in PIECES.iter().zip(shown(paws)).enumerate() {
        if on {
            p.inner(if i < MOVING { at } else { at.offset(dx, dy) }, |p| piece(p, o));
        }
        if i == MOVING && paws.grip {
            p.inner(at, |p| arm(p, o, paws));
        }
    }
}

/// The arm on the compositor. `x` and `y` say where the mouse is, `g` how far the arm has got to it, 0–1,
/// and `d` how deep the paw is pressed.
struct Arm {
    visual: ShapeVisual,
    props: CompositionPropertySet,
}

impl Arm {
    fn new(gfx: &Gfx, size: (f32, f32), k: f32, o: Outfit) -> Result<Arm> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        visual.SetOpacity(0.0)?;
        let props = c.CreatePropertySet()?;
        for n in [h!("x"), h!("y"), h!("g"), h!("d")] {
            props.InsertScalar(n, 0.0)?;
        }
        let (ink, fur) = (c.CreateColorBrushWithColor(ui_color(rgb(INK)))?, c.CreateColorBrushWithColor(ui_color(rgb(o.dyes().limb)))?);
        let (mut lines, mut fills) = (vec![], vec![]);
        for i in 0..DISCS {
            let (t, r, line) = disc(i);
            let [a, b, e] = blend(t);
            let at = |rest: f32, there: f32, more: &str| format!("({:.3} + ({:.3} + {more}) * p.g)", rest * k, (there - rest) * k);
            let x = format!("{:.3} + {b:.5} * {} + {e:.5} * {}", a * SHOULDER.0 * k, at(ELBOW[0].0, ELBOW[1].0, "p.x * 0.5"), at(PAW[0].0, PAW[1].0, "p.x"));
            let y = format!("{:.3} + {b:.5} * {} + {e:.5} * {}", a * SHOULDER.1 * k, at(ELBOW[0].1, ELBOW[1].1, "0"), at(PAW[0].1, PAW[1].1, "p.y + p.d"));
            let geo = c.CreateEllipseGeometry()?;
            geo.SetRadius(Vector2 { X: r * k, Y: r * k })?;
            let move_it = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2({x}, {y})")))?;
            move_it.SetReferenceParameter(h!("p"), &props)?;
            geo.StartAnimation(h!("Center"), &move_it)?;
            if line > HAIR {
                let s = c.CreateSpriteShapeWithGeometry(&geo)?;
                s.SetStrokeBrush(&ink)?;
                s.SetStrokeThickness(line * 2.0 * k)?;
                lines.push(s);
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            s.SetFillBrush(&fur)?;
            fills.push(s);
        }
        let shapes = visual.Shapes()?;
        for s in lines.iter().chain(&fills) {
            shapes.Append(s)?;
        }
        Ok(Arm { visual, props })
    }
    /// Steady, for what is told many times a second: one step ends when the next begins.
    fn follow(&self, name: &HSTRING, to: f32, time: Duration) -> Result<()> {
        if time.is_zero() {
            return put(&self.props, name, to);
        }
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &c.CreateLinearEasingFunction()?)?;
        a.SetDuration(span(time))?;
        self.props.StartAnimation(name, &a)
    }
}

pub struct Cat {
    pub visual: ContainerVisual,
    pieces: Vec<Layer>,
    arm: Arm,
    scale: f32,
    pub outfit: Outfit,
    at: Cell<Paws>,
}

impl Cat {
    /// `at` in physical pixels.
    pub fn new(gfx: &Rc<Gfx>, at: Rect, scale: f32, outfit: Outfit) -> Result<Cat> {
        let visual = gfx.compositor.CreateContainerVisual()?;
        visual.SetSize(Vector2 { X: at.w, Y: at.h })?;
        visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        let kids = visual.Children()?;
        let arm = Arm::new(gfx, (at.w, at.h), scale, outfit)?;
        let mut pieces = vec![];
        for (i, (piece, on)) in PIECES.iter().zip(shown(&Paws::default())).enumerate() {
            let l = gfx.layer()?;
            l.paint(SIZE.0, SIZE.1, scale, |p| piece(p, outfit))?;
            l.visual.SetOpacity(if on { 1.0 } else { 0.0 })?;
            kids.InsertAtTop(&l.visual)?;
            if i >= MOVING {
                // On the same numbers as the arm, so that the paw never slips off the mouse.
                let e = gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(p.x, p.y, 0)"))?;
                e.SetReferenceParameter(h!("p"), &arm.props)?;
                l.visual.StartAnimation(h!("Offset"), &e)?;
            }
            if i == MOVING {
                kids.InsertAtTop(&arm.visual)?;
            }
            pieces.push(l);
        }
        Ok(Cat { visual, pieces, arm, scale, outfit, at: Cell::default() })
    }
    /// The pictures were lost with the graphics device.
    pub fn stale(&self) -> bool {
        self.pieces.iter().any(|l| l.stale())
    }
    pub fn pose(&self, p: Paws, on: Option<Spring>) -> Result<()> {
        let was = self.at.replace(p);
        let (now, before) = (shown(&p), shown(&was));
        let to = |on: bool| if on { 1.0 } else { 0.0 };
        // The arm comes back before the paw lies down, unless there is something to hit.
        let slowly = on.is_some() && was.grip && !p.grip && !p.right && !p.awake;
        let (time, after) = if slowly { (Duration::from_millis(70), Duration::from_millis(210)) } else { Default::default() };
        for (i, l) in self.pieces.iter().enumerate() {
            if now[i] != before[i] {
                if i == TOES && p.grip && on.is_some() {
                    // Once the paw is there.
                    fade(&l.visual, Some(0.0), 1.0, Duration::from_millis(60), Duration::from_millis(150))?;
                } else if slowly && i == RIGHT_DOWN {
                    fade(&l.visual, Some(0.0), 1.0, time, after)?;
                } else {
                    fade(&l.visual, None, to(now[i]), Duration::ZERO, Duration::ZERO)?;
                }
            } else if i == RIGHT_DOWN && now[i] && p.right && !was.right {
                // It may still be on its way in.
                fade(&l.visual, None, 1.0, Duration::ZERO, Duration::ZERO)?;
            }
        }
        if p.grip != was.grip {
            if slowly {
                // Gone only when the paw below it is there.
                fade(&self.arm.visual, Some(1.0), 0.0, time, after + time)?;
            } else {
                fade(&self.arm.visual, None, to(p.grip), Duration::ZERO, Duration::ZERO)?;
            }
            go(&self.arm.props, h!("g"), None, to(p.grip), on, Duration::ZERO)?;
        } else if (p.right || p.awake) && !p.grip && !(was.right || was.awake) {
            fade(&self.arm.visual, None, 0.0, Duration::ZERO, Duration::ZERO)?;
        }
        if p.click != was.click {
            go(&self.arm.props, h!("d"), None, to(p.click) * PRESS * self.scale, on, Duration::ZERO)?;
        }
        if p.mouse != was.mouse {
            let ((x, y), time) = (shift(&p), if on.is_some() { Duration::from_millis(48) } else { Duration::ZERO });
            self.arm.follow(h!("x"), x * self.scale, time)?;
            self.arm.follow(h!("y"), y * self.scale, time)?;
        }
        Ok(())
    }
}
