// An observer of the existing scheduler. Never drain the queue to obtain a sample.
use super::*;
use std::collections::VecDeque;

type Sample = (u32, [f32; 3]);
pub struct PositionTrace {
    pub start: Sample,
    pub points: Vec<Sample>,
    pub operations: Vec<Option<Sample>>,
    pub visits: Vec<(usize, u32, String, [f32; 3])>,
    pending: VecDeque<Option<usize>>,
    running: Vec<usize>,
}
impl PositionTrace {
    pub unsafe fn new(frame: u32, count: usize) -> Self {
        let start = (frame, overworld::player_position());
        Self {
            start,
            points: vec![start],
            operations: vec![None; count],
            visits: vec![],
            pending: VecDeque::from(vec![None; pending_input()]),
            running: vec![],
        }
    }
    pub fn observe(&mut self, frame: u32, pos: [f32; 3]) {
        if self.points.last().unwrap().1 != pos {
            self.points.push((frame, pos));
        }
    }
    pub unsafe fn input(&mut self, i: usize, queued: bool, frame: u32) {
        let pos = overworld::player_position();
        self.observe(frame, pos);
        if queued {
            self.pending.push_back(Some(i));
        } else {
            self.operations[i] = Some((frame, pos));
        }
    }
    pub unsafe fn frame(&mut self, frame: u32, before: usize) {
        let pos = overworld::player_position();
        self.observe(frame, pos);
        let used = before.saturating_sub(pending_input());
        if used > 0 || (!self.running.is_empty() && !player_move_pending()) {
            for i in self.running.drain(..) {
                self.operations[i] = Some((frame, pos));
            }
        }
        for _ in 0..used {
            if let Some(Some(i)) = self.pending.pop_front() {
                self.running.push(i);
            }
        }
        if !self.running.is_empty() && !player_move_pending() {
            for i in self.running.drain(..) {
                self.operations[i] = Some((frame, pos));
            }
        }
    }
}
