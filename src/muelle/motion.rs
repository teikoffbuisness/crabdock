// Copyright (c) 2026 Muelle contributors. MIT, see THIRD-PARTY-NOTICES.txt.
// Adapted from crafter-station/Muelle @ 0e9251c61ad026835f8a59d8a04be04d297934ff.
//! Event choreography only, from apps/dock/src/mascot.rs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Neutral,
    Happy,
    Love,
    Sad,
    Sleep,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emote {
    Heart,
    Drop,
    Sleep,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Fresh,
    Nervous,
    Exhausted,
    Greeting,
    Tidy,
    #[allow(dead_code)] // Visits are too short to nap; kept with its script.
    Sleepy,
}
/// One act, in seconds and cells, independent of the screen.
pub struct Script {
    pub seconds: f32,
    /// (time, x) of the crab's left edge, in pixels from the window's left.
    path: Vec<(f32, f32)>,
    /// (start, height in cells) of each hop, 0.45 s long.
    hops: Vec<(f32, f32)>,
    /// Trembling, from..to.
    shake: Option<(f32, f32)>,
    /// From each time on, this face.
    faces: Vec<(f32, Face)>,
    /// Intervals in which the legs step.
    walking: Vec<(f32, f32)>,
    /// The emote and when it shows.
    emote: Option<(Emote, f32, f32)>,
}

const STEP_FPS: f32 = 8.0;
const HOP: f32 = 0.45;

impl Script {
    pub fn new(act: Act, width: f32, crab: f32) -> Self {
        // Under the island the crab stands still, centred.
        let centre = (width - crab) / 2.0;
        match act {
            Act::Fresh => Self {
                seconds: 3.0,
                path: vec![(0.0, centre)],
                hops: vec![(0.35, 5.0), (0.85, 4.0), (1.55, 6.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (1.5, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 1.5, 2.65)),
            },
            Act::Nervous => Self {
                seconds: 2.8,
                path: vec![(0.0, centre)],
                hops: Vec::new(),
                shake: Some((0.35, 2.2)),
                faces: vec![(0.0, Face::Neutral), (0.35, Face::Sad)],
                walking: Vec::new(),
                emote: Some((Emote::Drop, 0.4, 2.4)),
            },
            Act::Exhausted => Self {
                seconds: 3.6,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 2.0)],
                shake: None,
                faces: vec![(0.0, Face::Sad), (1.0, Face::Sleep)],
                walking: Vec::new(),
                emote: Some((Emote::Sleep, 1.1, 3.25)),
            },
            // Walks in from the left, stops in the middle to wave with two
            // hops and a heart, and walks on out to the right.
            Act::Greeting => {
                let middle = width * 0.45 - crab / 2.0;
                Self {
                    seconds: 5.0,
                    path: vec![
                        (0.0, 0.0),
                        (1.8, middle),
                        (3.2, middle),
                        (5.0, width - crab),
                    ],
                    hops: vec![(1.9, 4.0), (2.45, 4.0)],
                    shake: None,
                    faces: vec![(0.0, Face::Happy), (1.9, Face::Love), (3.2, Face::Happy)],
                    walking: vec![(0.0, 1.8), (3.2, 5.0)],
                    emote: Some((Emote::Heart, 2.0, 3.1)),
                }
            }
            // On the recycle bin: one proud hop and a heart.
            Act::Tidy => Self {
                seconds: 2.4,
                path: vec![(0.0, centre)],
                hops: vec![(0.3, 5.0)],
                shake: None,
                faces: vec![(0.0, Face::Happy), (0.8, Face::Love)],
                walking: Vec::new(),
                emote: Some((Emote::Heart, 0.85, 2.0)),
            },
            // Shuffles in slowly from the right, stops and falls asleep.
            Act::Sleepy => {
                let rest = width * 0.62 - crab / 2.0;
                Self {
                    seconds: 5.4,
                    path: vec![(0.0, width - crab), (2.6, rest), (5.4, rest)],
                    hops: Vec::new(),
                    shake: None,
                    faces: vec![(0.0, Face::Neutral), (2.7, Face::Sleep)],
                    walking: vec![(0.0, 2.6)],
                    emote: Some((Emote::Sleep, 2.9, 5.1)),
                }
            }
        }
    }

    /// The crab's left edge at `t`.
    pub fn x_at(&self, t: f32) -> f32 {
        let Some(first) = self.path.first() else {
            return 0.0;
        };
        let mut previous = *first;
        for &(time, x) in &self.path {
            if t <= time {
                let span = (time - previous.0).max(f32::EPSILON);
                let progress = ((t - previous.0) / span).clamp(0.0, 1.0);
                return previous.1 + (x - previous.1) * progress;
            }
            previous = (time, x);
        }
        previous.1
    }

    fn face_at(&self, t: f32) -> Face {
        self.faces
            .iter()
            .rev()
            .find(|(from, _)| t >= *from)
            .map_or(Face::Neutral, |(_, face)| *face)
    }

    fn step_at(&self, t: f32) -> bool {
        self.walking
            .iter()
            .any(|(from, to)| t >= *from && t < *to && ((t - from) * STEP_FPS) as u32 % 2 == 1)
    }
}
impl Script {
    pub fn pose(&self, t: f32) -> (usize, f32, f32, Option<Emote>) {
        let walk = self.walking.iter().any(|&(a, b)| t >= a && t < b);
        let frame = match self.face_at(t) {
            Face::Sleep => 4 + (t as usize % 2),
            Face::Love => 6,
            Face::Sad => 1,
            _ if walk => 2 + self.step_at(t) as usize,
            _ => 0,
        };
        let lift = self
            .hops
            .iter()
            .find_map(|&(start, height)| {
                let u = (t - start) / HOP;
                (0.0..1.0)
                    .contains(&u)
                    .then_some(height * 4. * u * (1. - u))
            })
            .unwrap_or(0.);
        let shake = if self.shake.is_some_and(|(a, b)| t >= a && t < b) {
            (t * 43.).sin() * 2.
        } else {
            0.
        };
        let emote = self.emote.filter(|&(_, a, b)| t >= a && t < b).map(|v| v.0);
        (frame, lift, shake, emote)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wave_and_sleep() {
        let s = Script::new(Act::Greeting, 160., 30.);
        assert_eq!(s.x_at(5.), 130.);
        assert!(s.pose(2.1).1 > 3.);
        assert_eq!(Script::new(Act::Sleepy, 160., 30.).pose(3.).0, 5);
    }
}
