//! One authorization lifetime and its paired media owner. No sink factory is
//! invoked before a grant. All input and clock ticks pass through this owner.
use super::{Command, ConnectionId, Effect, Phase, Registry, SessionId, Shutdown, State};
use crate::{
    auth::Provider,
    media::{
        Clock, RtpPacket,
        av::{Av, Error as MediaError, Step},
        video::Fragment,
    },
    output::{AudioOutput, VideoSink},
};
use std::{io, time::Duration};

#[derive(Debug)]
pub enum Error<E> {
    Session(super::Error),
    Media(MediaError<E>),
    NotStreaming,
}

struct ShutdownSignal;
impl Shutdown for ShutdownSignal {
    fn run(&mut self, _: Phase) -> io::Result<()> {
        Ok(())
    }
}

pub struct Receiver<'a, P: Provider, A: AudioOutput<V::Error>, V: VideoSink> {
    clock: &'a dyn Clock,
    registry: Registry<P, ShutdownSignal>,
    id: SessionId,
    output: Option<Av<'a, A, V>>,
}
impl<'a, P: Provider, A: AudioOutput<V::Error>, V: VideoSink> Receiver<'a, P, A, V> {
    pub fn connect(
        clock: &'a dyn Clock,
        provider: P,
        timeout: Duration,
    ) -> Result<Self, super::Error> {
        let mut registry = Registry::new(1, timeout);
        registry.advance_to(clock.now())?;
        let id = registry.connect(ConnectionId(0), provider, ShutdownSignal)?;
        registry.step(&id, Command::Authorize)?;
        Ok(Self {
            clock,
            registry,
            id,
            output: None,
        })
    }
    pub fn state(&mut self) -> Result<State, Error<V::Error>> {
        self.registry
            .advance_to(self.clock.now())
            .map_err(Error::Session)?;
        if let Some(state) = self.registry.state(&self.id) {
            return Ok(state);
        }
        self.close()?;
        Ok(State::Closed)
    }
    pub fn start(
        &mut self,
        create: impl FnOnce() -> Result<Av<'a, A, V>, MediaError<V::Error>>,
    ) -> Result<(), Error<V::Error>> {
        if self.state()? != State::Ready {
            return Err(Error::NotStreaming);
        }
        let output = create().map_err(Error::Media)?;
        self.output = Some(output);
        self.transition(Command::Start)
    }
    fn transition(&mut self, cmd: Command) -> Result<(), Error<V::Error>> {
        self.state()?;
        self.registry.step(&self.id, cmd).map_err(Error::Session)?;
        let (_, effect) = self
            .registry
            .pop_effect(&self.id)
            .ok_or(Error::NotStreaming)?;
        let out = self.output.as_mut().ok_or(Error::NotStreaming)?;
        let result = match effect {
            Effect::Start => Ok(()),
            Effect::Pause => out.set_paused(true),
            Effect::Resume => out.set_paused(false),
            Effect::Reset(state) => out
                .flush()
                .and_then(|_| out.set_paused(state == State::Paused)),
            Effect::Completed(_) => {
                unreachable!("this owner does not submit asynchronous completions")
            }
        };
        if let Err(error) = result {
            let _ = self.close();
            return Err(Error::Media(error));
        }
        Ok(())
    }
    pub fn pause(&mut self) -> Result<(), Error<V::Error>> {
        self.transition(Command::Pause)
    }
    pub fn resume(&mut self) -> Result<(), Error<V::Error>> {
        self.transition(Command::Resume)
    }
    pub fn flush(&mut self) -> Result<u64, Error<V::Error>> {
        self.transition(Command::Flush)?;
        self.output
            .as_ref()
            .map(Av::generation)
            .ok_or(Error::NotStreaming)
    }
    fn streaming(&mut self) -> Result<&mut Av<'a, A, V>, Error<V::Error>> {
        if self.state()? != State::Streaming {
            return Err(Error::NotStreaming);
        }
        self.output.as_mut().ok_or(Error::NotStreaming)
    }
    pub fn audio(&mut self, generation: u64, packet: RtpPacket<'_>) -> Result<(), Error<V::Error>> {
        self.streaming()?
            .push_audio(generation, packet)
            .map_err(Error::Media)
    }
    pub fn video(&mut self, part: Fragment<'_>) -> Result<(), Error<V::Error>> {
        self.streaming()?.push_video(part).map_err(Error::Media)
    }
    pub fn poll(&mut self) -> Result<Step, Error<V::Error>> {
        self.state()?;
        self.output
            .as_mut()
            .ok_or(Error::NotStreaming)?
            .poll()
            .map_err(|error| {
                let _ = self.close();
                Error::Media(error)
            })
    }
    pub fn close(&mut self) -> Result<(), Error<V::Error>> {
        let closed = self.registry.shutdown();
        if let Some(mut owner) = self.output.take() {
            owner.close().map_err(Error::Media)?;
        }
        closed.map_err(Error::Session)
    }
}
impl<P: Provider, A: AudioOutput<V::Error>, V: VideoSink> Drop for Receiver<'_, P, A, V> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
