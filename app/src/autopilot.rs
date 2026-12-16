//! A scripted pointer and keyboard for testing the real window, off unless `LWX_AUTOPILOT` names a
//! script. The script's input is fed into egui's raw input, so everything downstream (hit testing,
//! the editing core, the renderer, the GPU) runs for real; it is how the frame times and screenshots
//! in the README were taken without a mouse.
//!
//! One command per line, `#` starts a comment. Positions are *scene* units, mapped through the
//! current view and the canvas' place in the window, so a script doesn't depend on the window size.
//!
//! ```text
//! wait 1.0               seconds with continuous repaints
//! pause 1.0              seconds with normal event-driven repaints
//! move X Y               pointer to a scene position
//! down | up              primary button at the pointer
//! drag X Y [FRAMES]      move to X Y in FRAMES steps (default 30), one per frame
//! key NAME [shift] [cmd] [alt]   press and release a key (egui key names: A, Enter, Escape, Delete, ...)
//! type TEXT              text input (as typed into a focused text box)
//! hold shift|alt|cmd     keep a modifier down for the following events
//! release shift|alt|cmd
//! shot NAME              print "SHOT NAME" on stderr, then wait 1.5 s so a screenshot can be taken
//! stats NAME             print "STATS NAME ..." with the frame times since the previous stats line
//! quit
//! ```

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, pos2};

use crate::view::View;

enum Step {
    Wait(Duration),
    Pause(Duration),
    Move(Pos2),
    Down,
    Up,
    Drag { to: Pos2, frames: u32 },
    Key(Key, Modifiers),
    Type(String),
    Hold(char, bool),
    Shot(String),
    Stats(String),
    Quit,
}

pub struct Autopilot {
    steps: VecDeque<Step>,
    wait_until: Option<Instant>,
    pause_until: Option<Instant>,
    /// The pointer in scene units.
    scene_pos: Pos2,
    /// An ongoing drag: remaining frames and the per-frame step in scene units.
    drag: Option<(u32, Pos2, Pos2)>,
    modifiers: Modifiers,
    /// Frame intervals (ms) since the last `stats`.
    frames: Vec<f32>,
    /// CPU time of each `App::update` (ms) since the last `stats`.
    pub cpu_ms: Vec<f32>,
    last_frame: Option<Instant>,
}

impl Autopilot {
    /// Reads the script named by `LWX_AUTOPILOT`, if set.
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os("LWX_AUTOPILOT")?;
        let text = std::fs::read_to_string(&path).inspect_err(|e| eprintln!("autopilot: {e}")).ok()?;
        Some(Self::parse(&text))
    }

    fn parse(text: &str) -> Self {
        let mut steps = VecDeque::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            let nums: Vec<f32> = rest.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            let step = match word {
                "pause" => Step::Pause(Duration::from_secs_f32(nums.first().copied().unwrap_or(0.5))),
                "wait" => Step::Wait(Duration::from_secs_f32(nums.first().copied().unwrap_or(0.5))),
                "move" if nums.len() >= 2 => Step::Move(pos2(nums[0], nums[1])),
                "down" => Step::Down,
                "up" => Step::Up,
                "drag" if nums.len() >= 2 => {
                    Step::Drag { to: pos2(nums[0], nums[1]), frames: nums.get(2).map_or(30, |f| *f as u32) }
                }
                "key" => {
                    let mut parts = rest.split_whitespace();
                    let Some(key) = parts.next().and_then(Key::from_name) else {
                        eprintln!("autopilot: unknown key in `{line}`");
                        continue;
                    };
                    let mut m = Modifiers::NONE;
                    for part in parts {
                        match part {
                            "shift" => m.shift = true,
                            "alt" => m.alt = true,
                            "cmd" | "ctrl" => {
                                m.command = true;
                                m.ctrl = !cfg!(target_os = "macos");
                            }
                            _ => {}
                        }
                    }
                    Step::Key(key, m)
                }
                "type" => Step::Type(rest.to_string()),
                "hold" | "release" => Step::Hold(rest.trim().chars().next().unwrap_or('s'), word == "hold"),
                "shot" => Step::Shot(rest.to_string()),
                "stats" => Step::Stats(rest.to_string()),
                "quit" => Step::Quit,
                _ => {
                    eprintln!("autopilot: can't read `{line}`");
                    continue;
                }
            };
            steps.push_back(step);
        }
        Self {
            steps,
            wait_until: None,
            pause_until: None,
            scene_pos: Pos2::ZERO,
            drag: None,
            modifiers: Modifiers::NONE,
            frames: Vec::new(),
            cpu_ms: Vec::new(),
            last_frame: None,
        }
    }

    /// Where a scene position is in the window: the view maps it into the canvas, which starts at
    /// `origin` (below the tab bar).
    fn screen(view: &View, origin: Pos2, scene: Pos2) -> Pos2 {
        origin + view.scene_to_canvas(scene).to_vec2()
    }

    /// Adds this frame's scripted input to `raw`. Call from `raw_input_hook`.
    pub fn feed(&mut self, ctx: &Context, view: &View, origin: Pos2, raw: &mut RawInput, render_ms: &mut Vec<f32>) {
        let now = Instant::now();
        if let Some(last) = self.last_frame.replace(now) {
            self.frames.push(now.duration_since(last).as_secs_f32() * 1000.0);
        }
        raw.modifiers = self.modifiers;
        if self.steps.is_empty() && self.drag.is_none() {
            return;
        }
        if self.pause_until.is_some_and(|t| now < t) {
            return;
        }
        self.pause_until = None;
        ctx.request_repaint();
        if self.wait_until.is_some_and(|t| now < t) {
            return;
        }
        self.wait_until = None;

        if let Some((left, at, step)) = self.drag.take() {
            self.scene_pos = if left <= 1 { at } else { pos2(self.scene_pos.x + step.x, self.scene_pos.y + step.y) };
            raw.events.push(Event::PointerMoved(Self::screen(view, origin, self.scene_pos)));
            if left > 1 {
                self.drag = Some((left - 1, at, step));
            }
            return;
        }
        let Some(step) = self.steps.pop_front() else { return };
        let pointer = Self::screen(view, origin, self.scene_pos);
        match step {
            Step::Pause(d) => self.pause_until = Some(now + d),
            Step::Wait(d) => self.wait_until = Some(now + d),
            Step::Move(to) => {
                self.scene_pos = to;
                raw.events.push(Event::PointerMoved(Self::screen(view, origin, to)));
            }
            Step::Down | Step::Up => raw.events.push(Event::PointerButton {
                pos: pointer,
                button: PointerButton::Primary,
                pressed: matches!(step, Step::Down),
                modifiers: self.modifiers,
            }),
            Step::Drag { to, frames } => {
                let frames = frames.max(1);
                let delta = pos2((to.x - self.scene_pos.x) / frames as f32, (to.y - self.scene_pos.y) / frames as f32);
                self.drag = Some((frames, to, delta));
            }
            Step::Key(key, mut m) => {
                m.shift |= self.modifiers.shift;
                m.alt |= self.modifiers.alt;
                for pressed in [true, false] {
                    raw.events.push(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: m });
                }
            }
            Step::Type(text) => raw.events.push(Event::Text(text)),
            Step::Hold(which, down) => match which {
                's' => self.modifiers.shift = down,
                'a' => self.modifiers.alt = down,
                _ => {
                    self.modifiers.command = down;
                    self.modifiers.ctrl = down && !cfg!(target_os = "macos");
                }
            },
            Step::Shot(name) => {
                eprintln!("SHOT {name}");
                self.wait_until = Some(now + Duration::from_millis(1500));
            }
            Step::Stats(name) => {
                self.report(&name, std::mem::take(render_ms));
            }
            Step::Quit => {
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            }
        }
    }

    // A delayed wake must be scheduled inside the egui pass, after begin_pass
    // resets requests from the raw input hook.
    pub fn schedule_resume(&self, ctx: &Context) {
        if let Some(until) = self.pause_until {
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
        }
    }

    fn report(&mut self, name: &str, render_ms: Vec<f32>) {
        let summary = |mut v: Vec<f32>| {
            if v.is_empty() {
                return "n=0".to_string();
            }
            v.sort_by(f32::total_cmp);
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            let pick = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
            format!("n={} mean={mean:.2} median={:.2} p95={:.2} max={:.2}", v.len(), pick(0.5), pick(0.95), pick(1.0))
        };
        let (frames, cpu) = (std::mem::take(&mut self.frames), std::mem::take(&mut self.cpu_ms));
        eprintln!(
            "STATS {name} frame_interval_ms[{}] update_cpu_ms[{}] render_ms[{}]",
            summary(frames),
            summary(cpu),
            summary(render_ms)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn scene_positions_land_below_the_tab_bar() {
        let view = View { zoom: 2.0, scroll: vec2(10.0, 20.0) };
        // Scene (30, 50) is 40 x 60 points into the canvas, which starts 36 points down.
        assert_eq!(Autopilot::screen(&view, pos2(0.0, 36.0), pos2(30.0, 50.0)), pos2(40.0, 96.0));
    }
}
