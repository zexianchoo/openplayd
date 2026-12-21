//! Reassembly for ordered clear fixtures, not a mirroring wire parser.
use super::video::{Error, Format, Fragment, Limits};
use crate::output::Frame;
use std::{collections::VecDeque, time::Duration};

#[derive(Default)]
pub(super) struct Queue {
    ready: VecDeque<Frame>,
    ready_bytes: usize,
    partial: Option<Frame>,
    latest: Option<u64>,
    completed: Option<(u64, Duration, Format)>,
}

impl Queue {
    pub fn usage(&self) -> Limits {
        Limits {
            frames: self.ready.len() + usize::from(self.partial.is_some()),
            bytes: self.ready_bytes + self.partial.as_ref().map_or(0, |f| f.format.bytes()),
        }
    }

    pub fn front(&self) -> Option<&Frame> {
        self.ready.front()
    }

    pub fn pop(&mut self) {
        if let Some(frame) = self.ready.pop_front() {
            self.ready_bytes -= frame.data.len();
        }
    }

    pub fn push<E>(&mut self, part: Fragment<'_>, limits: Limits) -> Result<(), Error<E>> {
        if self.latest.is_some_and(|seq| part.sequence < seq) {
            return Err(Error::Late);
        }
        // Consume even rejected starts. Only a successfully completed predecessor
        // permits another non-sync frame. A late fragment cannot disturb a newer one.
        let continuing = self.latest == Some(part.sequence);
        self.latest = Some(part.sequence);
        let pending = self.partial.take();
        let mut frame = if continuing {
            let frame = pending.ok_or(Error::Late)?;
            if (part.format, part.pts, part.sync) != (frame.format, frame.pts, frame.sync) {
                return Err(Error::InvalidFragment);
            }
            frame
        } else {
            drop(pending);
            self.start(part, limits)?
        };
        let size = frame.format.bytes();
        if part.offset != frame.data.len()
            || part.data.is_empty()
            || part.data.len() > size - frame.data.len()
        {
            return Err(Error::InvalidFragment);
        }
        frame.data.extend_from_slice(part.data);
        if frame.data.len() == size {
            self.completed = Some((frame.sequence, frame.pts, frame.format));
            self.ready_bytes += size;
            self.ready.push_back(frame);
        } else {
            self.partial = Some(frame);
        }
        Ok(())
    }

    fn start<E>(&self, part: Fragment<'_>, limits: Limits) -> Result<Frame, Error<E>> {
        let size = part.format.bytes();
        if size == 0 || part.offset != 0 || part.data.is_empty() || part.data.len() > size {
            return Err(Error::InvalidFragment);
        }
        if size > limits.bytes {
            return Err(Error::TooLarge);
        }
        if self.completed.is_some_and(|(_, pts, _)| part.pts < pts) {
            return Err(Error::Late);
        }
        if !part.sync
            && !self.completed.is_some_and(|(seq, _, format)| {
                seq.checked_add(1) == Some(part.sequence) && format == part.format
            })
        {
            return Err(Error::NeedSync);
        }
        if self.ready.len() >= limits.frames || size > limits.bytes - self.ready_bytes {
            return Err(Error::Full);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size).map_err(|_| Error::TooLarge)?;
        Ok(Frame {
            generation: part.generation,
            sequence: part.sequence,
            pts: part.pts,
            sync: part.sync,
            format: part.format,
            data,
        })
    }
}
