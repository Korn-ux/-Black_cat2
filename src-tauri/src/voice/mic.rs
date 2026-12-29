//! Microphone capture with cpal. The stream only exists while push-to-talk
//! is held, so the OS mic indicator is off the rest of the time.

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 16_000;
/// Stop collecting after this long (a stuck key shouldn't fill memory).
const MAX_SECONDS: usize = 60;

enum Cmd {
    Start(String, Sender<Result<()>>),
    Stop(Sender<Vec<f32>>),
    /// Hand over what was heard so far (16 kHz) and keep recording.
    Drain(Sender<Vec<f32>>),
}

/// Owns a thread that holds the cpal stream (streams aren't `Send` everywhere).
pub struct Mic {
    tx: Mutex<Sender<Cmd>>,
}

impl Mic {
    pub fn new() -> Self {
        let (tx, rx) = channel::<Cmd>();
        std::thread::Builder::new()
            .name("mic".into())
            .spawn(move || {
                let mut active: Option<(cpal::Stream, Arc<Mutex<Vec<f32>>>, u32)> = None;
                for cmd in rx {
                    match cmd {
                        Cmd::Start(device, reply) => {
                            if active.is_some() {
                                let _ = reply.send(Ok(()));
                                continue;
                            }
                            match open(&device) {
                                Ok(a) => {
                                    active = Some(a);
                                    let _ = reply.send(Ok(()));
                                }
                                Err(e) => {
                                    let _ = reply.send(Err(e));
                                }
                            }
                        }
                        Cmd::Drain(reply) => {
                            let samples = match active.as_ref() {
                                Some((_, buf, rate)) => {
                                    let raw = std::mem::take(&mut *buf.lock().unwrap());
                                    resample(&raw, *rate, RATE)
                                }
                                None => Vec::new(),
                            };
                            let _ = reply.send(samples);
                        }
                        Cmd::Stop(reply) => {
                            let samples = match active.take() {
                                Some((stream, buf, rate)) => {
                                    drop(stream);
                                    let raw = std::mem::take(&mut *buf.lock().unwrap());
                                    resample(&raw, rate, RATE)
                                }
                                None => Vec::new(),
                            };
                            let _ = reply.send(samples);
                        }
                    }
                }
            })
            .expect("spawn mic thread");
        Self { tx: Mutex::new(tx) }
    }

    /// Start recording from `device` (a name from `input_devices()`; "" = system default).
    pub fn start(&self, device: &str) -> Result<()> {
        let (tx, rx) = channel();
        self.tx.lock().unwrap().send(Cmd::Start(device.to_string(), tx))?;
        rx.recv()?
    }

    /// What was heard since the last drain (16 kHz mono); recording continues.
    pub fn drain(&self) -> Vec<f32> {
        let (tx, rx) = channel();
        if self.tx.lock().unwrap().send(Cmd::Drain(tx)).is_err() {
            return Vec::new();
        }
        rx.recv().unwrap_or_default()
    }

    /// Stop and return what was heard, as 16 kHz mono.
    pub fn stop(&self) -> Vec<f32> {
        let (tx, rx) = channel();
        if self.tx.lock().unwrap().send(Cmd::Stop(tx)).is_err() {
            return Vec::new();
        }
        rx.recv().unwrap_or_default()
    }
}

/// Names of the microphones Windows knows about.
pub fn input_devices() -> Vec<String> {
    let Ok(devices) = cpal::default_host().input_devices() else { return Vec::new() };
    let mut names: Vec<String> = devices.filter_map(|d| d.description().ok().map(|x| x.name().to_string())).collect();
    names.dedup();
    names
}

fn open(name: &str) -> Result<(cpal::Stream, Arc<Mutex<Vec<f32>>>, u32)> {
    let host = cpal::default_host();
    let chosen = if name.is_empty() {
        None
    } else {
        host.input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.description().is_ok_and(|x| x.name() == name)))
    };
    // A mic that was unplugged falls back to the default one.
    let device = chosen
        .or_else(|| host.default_input_device())
        .ok_or_else(|| anyhow!("no microphone found"))?;
    let supported = device.default_input_config()?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let config = supported.config();
    let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 5)));
    let limit = rate as usize * MAX_SECONDS;

    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, channels, buf.clone(), limit),
        SampleFormat::I16 => build::<i16>(&device, config, channels, buf.clone(), limit),
        SampleFormat::U16 => build::<u16>(&device, config, channels, buf.clone(), limit),
        SampleFormat::I32 => build::<i32>(&device, config, channels, buf.clone(), limit),
        SampleFormat::U8 => build::<u8>(&device, config, channels, buf.clone(), limit),
        other => Err(anyhow!("unsupported microphone format {other:?}")),
    }?;
    stream.play()?;
    Ok((stream, buf, rate))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    buf: Arc<Mutex<Vec<f32>>>,
    limit: usize,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| {
            let Ok(mut b) = buf.lock() else { return };
            if b.len() >= limit {
                return;
            }
            // Mix down to mono.
            for frame in data.chunks(channels.max(1)) {
                let sum: f32 = frame.iter().map(|&s| s.to_sample::<f32>()).sum();
                b.push(sum / frame.len() as f32);
            }
        },
        |e| eprintln!("microphone error: {e}"),
        None,
    )?;
    Ok(stream)
}

/// Linear-interpolation resampling (fine for speech going into ASR).
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = ((input.len() as f64) / ratio).floor() as usize;
    (0..n)
        .map(|i| {
            let pos = i as f64 * ratio;
            let j = pos as usize;
            let frac = (pos - j as f64) as f32;
            let a = input[j];
            let b = *input.get(j + 1).unwrap_or(&a);
            a + (b - a) * frac
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_48k_to_16k_keeps_duration_and_shape() {
        let input: Vec<f32> = (0..48_000).map(|i| (i as f32 / 48.0).sin()).collect();
        let out = resample(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        for (i, v) in out.iter().enumerate().step_by(997) {
            assert!((v - input[i * 3]).abs() < 1e-3);
        }
        assert_eq!(resample(&[0.5, 0.25], 16_000, 16_000), vec![0.5, 0.25]);
    }
}
