//! Small geometry and input types shared by the whole API. Everything is in scene units
//! (Excalidraw canvas coordinates, y pointing down) unless noted.

/// A point in scene space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl From<[f64; 2]> for Point {
    fn from(p: [f64; 2]) -> Self {
        Self { x: p[0], y: p[1] }
    }
}

impl From<Point> for [f64; 2] {
    fn from(p: Point) -> Self {
        [p.x, p.y]
    }
}

/// An axis-aligned rectangle (`x`, `y` is the top-left corner).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    /// The rectangle spanned by two corners, in any order (a selection box drag).
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self { x: a.x.min(b.x), y: a.y.min(b.y), width: (a.x - b.x).abs(), height: (a.y - b.y).abs() }
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.x + self.width && p.y >= self.y && p.y <= self.y + self.height
    }
}

/// A rectangle rotated by `angle` radians (clockwise on screen) about its own centre. Used for
/// selection outlines and handles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OrientedRect {
    /// Top-left corner of the *unrotated* rectangle.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
}

impl OrientedRect {
    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The four corners after rotation: top-left, top-right, bottom-right, bottom-left.
    pub fn corners(&self) -> [Point; 4] {
        let c = self.center();
        let (sin, cos) = self.angle.sin_cos();
        let rot = |x: f64, y: f64| {
            let (dx, dy) = (x - c.x, y - c.y);
            Point::new(c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos)
        };
        [
            rot(self.x, self.y),
            rot(self.x + self.width, self.y),
            rot(self.x + self.width, self.y + self.height),
            rot(self.x, self.y + self.height),
        ]
    }
}

/// Keyboard modifiers held during a gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// Keep aspect ratio (resize), snap rotation to 15 degrees, constrain a line to 15 degree
    /// steps, make a shape square.
    pub shift: bool,
    /// Resize / create from the centre.
    pub alt: bool,
    /// Cmd on macOS, Ctrl elsewhere. Disables binding of arrow end points and grid snapping.
    pub ctrl: bool,
}
