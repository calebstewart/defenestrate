//! The beeps, played on the desktop outside.

use anyhow::Result;
use pulseaudio::{AsPlaybackSource, Client, protocol};
use std::{sync::mpsc, thread, time::Duration};

const RATE: u32 = 48_000;
/// Halfway between the notes such beepers had.
const PITCH: u32 = 2700;
/// Three of them, this long and this far apart, in milliseconds.
const BEEPS: u32 = 3;
const BEEP: u32 = 80;
const APART: u32 = 160;
/// Quiet enough to miss if you like.
const LOUD: f32 = 0.06;
/// The sound server may never answer.
const PATIENCE: Duration = Duration::from_secs(3);

pub struct Sound {
    beeps: mpsc::SyncSender<()>,
}

/// One moment of it.
fn sample(at: u32) -> i16 {
    let ms = at * 1000 / RATE;
    if ms >= BEEPS * APART || ms % APART >= BEEP {
        return 0;
    }
    // Two overtones give it its edge. A plain square would hiss.
    let turn = std::f32::consts::TAU * (at * PITCH % RATE) as f32 / RATE as f32;
    let wave = turn.sin() + (turn * 3.0).sin() / 3.0;
    // A short slope at both ends, or it clicks.
    let into = at % (APART * RATE / 1000);
    let left = BEEP * RATE / 1000 - into;
    let slope = (into.min(left) as f32 / (RATE as f32 * 0.002)).min(1.0);
    (wave * slope * LOUD * f32::from(i16::MAX)) as i16
}

/// All of it, ready to play.
fn beeps() -> Vec<u8> {
    let all = 0..BEEPS * APART * RATE / 1000;
    all.flat_map(|at| sample(at).to_le_bytes()).collect()
}

fn play(volume: protocol::ChannelVolume) -> Result<()> {
    let client = Client::from_env(c"Defenestrate")?;
    let params = protocol::PlaybackStreamParams {
        sample_spec: protocol::SampleSpec {
            format: protocol::SampleFormat::S16Le,
            channels: 1,
            sample_rate: RATE,
        },
        channel_map: protocol::ChannelMap::mono(),
        cvolume: Some(volume),
        sink_name: Some(protocol::DEFAULT_SINK.to_owned()),
        ..Default::default()
    };
    let (sound, mut at) = (beeps(), 0);
    let source = move |out: &mut [u8]| {
        let count = out.len().min(sound.len() - at);
        out[..count].copy_from_slice(&sound[at..at + count]);
        at += count;
        count
    };
    zbus::block_on(async {
        let source = source.as_playback_source();
        let stream = client.create_playback_stream(params, source).await?;
        stream.play_all().await
    })?;
    Ok(())
}

impl Sound {
    /// On a thread of its own, as a sound server can take its time.
    pub fn new() -> std::io::Result<Sound> {
        let (beeps, wanted) = mpsc::sync_channel(0);
        thread::Builder::new().name("beeps".into()).spawn(move || {
            let mut said = false;
            while wanted.recv().is_ok() {
                let (done, wait) = mpsc::channel();
                thread::spawn(move || done.send(play(protocol::ChannelVolume::norm(1))));
                let result = wait.recv_timeout(PATIENCE);
                let result = result.unwrap_or_else(|_| Err(anyhow::anyhow!("no answer")));
                if let Err(error) = result
                    && !std::mem::replace(&mut said, true)
                {
                    tracing::warn!("no sound: {error}");
                }
            }
        })?;
        Ok(Sound { beeps })
    }

    /// Beep, unless it does already.
    pub fn beep(&self) {
        let _ = self.beeps.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_short_and_quiet_beeps() {
        let all: Vec<i16> = (0..RATE / 2).map(sample).collect();
        let loud = |ms: u32| {
            let at = (ms * RATE / 1000) as usize;
            all[at..at + 480].iter().any(|s| s.abs() > 500)
        };
        let heard: Vec<bool> = (0..48).map(|i| loud(i * 10)).collect();
        let starts = heard.windows(2).filter(|w| !w[0] && w[1]).count();
        assert_eq!(starts + heard[0] as usize, 3);
        assert!(all.iter().all(|s| s.unsigned_abs() < i16::MAX as u16 / 8));
        // It starts and ends at rest.
        assert_eq!((all[0], all[all.len() - 1]), (0, 0));
        assert_eq!(beeps().len() as u32, BEEPS * APART * RATE / 1000 * 2);
    }

    /// Needs a sound server, so only when asked for. You hear nothing.
    #[test]
    #[ignore]
    fn plays_to_the_end() {
        let start = std::time::Instant::now();
        play(protocol::ChannelVolume::muted(1)).unwrap();
        assert!(start.elapsed() > Duration::from_millis(300));
    }
}
