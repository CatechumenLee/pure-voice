use anyhow::{anyhow, bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Sample, SampleFormat, SizedSample,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc as sync, Arc,
    },
    thread,
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::config::General;

pub const PACKET_BYTES: usize = 3200;
const TARGET: u64 = 16_000;
const METER_SAMPLES: usize = 960;

struct Resampler {
    source: u64,
    phase: u64,
    sum: f64,
    packet: Vec<u8>,
    square_sum: f64,
    meter_count: usize,
}

impl Resampler {
    fn new(source: u32) -> Self {
        Self {
            source: source.into(),
            phase: 0,
            sum: 0.0,
            packet: Vec::with_capacity(PACKET_BYTES),
            square_sum: 0.0,
            meter_count: 0,
        }
    }

    // A fractional box filter accounts for every input interval, including rates below 16 kHz.
    fn push(&mut self, sample: f64, mut emit: impl FnMut(Vec<u8>), mut meter: impl FnMut(f32)) {
        let mut remaining = TARGET;
        while remaining > 0 {
            let count = remaining.min(self.source - self.phase);
            self.sum += sample * count as f64;
            self.phase += count;
            remaining -= count;
            if self.phase == self.source {
                let value = (self.sum / self.source as f64).clamp(-1.0, 1.0);
                let pcm = (value * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
                self.packet.extend(pcm.to_le_bytes());
                if self.packet.len() == PACKET_BYTES {
                    emit(std::mem::replace(
                        &mut self.packet,
                        Vec::with_capacity(PACKET_BYTES),
                    ));
                }
                self.square_sum += value * value;
                self.meter_count += 1;
                if self.meter_count == METER_SAMPLES {
                    meter((self.square_sum / METER_SAMPLES as f64).sqrt() as f32);
                    self.square_sum = 0.0;
                    self.meter_count = 0;
                }
                self.sum = 0.0;
                self.phase = 0;
            }
        }
    }

    fn flush(mut self, emit: impl FnOnce(Vec<u8>)) {
        if !self.packet.is_empty() {
            self.packet.resize(PACKET_BYTES, 0);
            emit(self.packet);
        }
    }
}

pub fn microphones() -> Result<Vec<String>> {
    let mut names: Vec<_> = cpal::default_host()
        .input_devices()?
        .filter_map(|d| d.name().ok())
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: sync::SyncSender<Vec<f32>>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels);
    let overflow = failed.clone();
    Ok(device.build_input_stream(
        config,
        move |input: &[T], _| {
            let mono = input
                .chunks_exact(channels)
                .map(|frame| {
                    frame
                        .iter()
                        .map(|v| {
                            let sample = f32::from_sample(*v);
                            if sample.is_finite() {
                                sample
                            } else {
                                0.0
                            }
                        })
                        .sum::<f32>()
                        / channels as f32
                })
                .collect();
            if let Err(sync::TrySendError::Full(_)) = tx.try_send(mono) {
                overflow.store(true, Ordering::Relaxed);
            }
        },
        move |_| {
            failed.store(true, Ordering::Relaxed);
        },
        None,
    )?)
}

pub struct Capture {
    pub pcm: mpsc::Receiver<Vec<u8>>,
    pub finished: oneshot::Receiver<Result<()>>,
}

pub fn start(
    cfg: General,
    stop: CancellationToken,
    cancel: CancellationToken,
    meter: impl Fn(f32) + Send + 'static,
) -> Result<Capture> {
    let (pcm_tx, pcm) = mpsc::channel(100);
    let (done, finished) = oneshot::channel();
    thread::Builder::new()
        .name("purevoice-audio".into())
        .spawn(move || {
            let result = capture(&cfg, &stop, &cancel, pcm_tx, meter);
            let _ = done.send(result);
        })?;
    Ok(Capture { pcm, finished })
}

fn capture(
    cfg: &General,
    stop: &CancellationToken,
    cancel: &CancellationToken,
    output: mpsc::Sender<Vec<u8>>,
    meter: impl Fn(f32),
) -> Result<()> {
    let host = cpal::default_host();
    let device = if cfg.microphone.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()?
            .find(|d| d.name().is_ok_and(|name| name == cfg.microphone))
    }
    .context("找不到配置的麦克风")?;
    let supported = device
        .default_input_config()
        .context("无法读取麦克风格式")?;
    let config = supported.config();
    if config.channels == 0 || config.sample_rate.0 == 0 {
        bail!("麦克风格式无效");
    }
    let (raw, input) = sync::sync_channel(64);
    let failed = Arc::new(AtomicBool::new(false));
    let stream = match supported.sample_format() {
        SampleFormat::I8 => build::<i8>(&device, &config, raw, failed.clone()),
        SampleFormat::I16 => build::<i16>(&device, &config, raw, failed.clone()),
        SampleFormat::I24 => build::<cpal::I24>(&device, &config, raw, failed.clone()),
        SampleFormat::I32 => build::<i32>(&device, &config, raw, failed.clone()),
        SampleFormat::I64 => build::<i64>(&device, &config, raw, failed.clone()),
        SampleFormat::U8 => build::<u8>(&device, &config, raw, failed.clone()),
        SampleFormat::U16 => build::<u16>(&device, &config, raw, failed.clone()),
        SampleFormat::U32 => build::<u32>(&device, &config, raw, failed.clone()),
        SampleFormat::U64 => build::<u64>(&device, &config, raw, failed.clone()),
        SampleFormat::F32 => build::<f32>(&device, &config, raw, failed.clone()),
        SampleFormat::F64 => build::<f64>(&device, &config, raw, failed.clone()),
        _ => Err(anyhow!("麦克风样本格式不受支持")),
    }?;
    if cancel.is_cancelled() {
        return Ok(());
    }
    // Play the cue before muting, then hold the restorer on this COM thread until capture ends.
    if cfg.sound {
        platform::cue(true);
    }
    let mute = if cfg.mute_system {
        match platform::MuteGuard::new() {
            Ok(guard) => Some(guard),
            Err(error) => {
                eprintln!("录音期间静音系统播放失败（已降级继续录音）：{error}");
                None
            }
        }
    } else {
        None
    };
    stream.play().context("无法启动麦克风")?;

    let mut resampler = Resampler::new(config.sample_rate.0);
    let queue_full = AtomicBool::new(false);
    let emit = |packet| {
        if let Err(mpsc::error::TrySendError::Full(_)) = output.try_send(packet) {
            queue_full.store(true, Ordering::Relaxed);
        }
    };
    let mut consume = |samples: Vec<f32>| {
        for sample in samples {
            resampler.push(sample.into(), &emit, &meter);
        }
    };
    let result = loop {
        if cancel.is_cancelled() || output.is_closed() {
            break Ok(());
        }
        if failed.load(Ordering::Relaxed) {
            break Err(anyhow!("麦克风断开或音频缓冲溢出"));
        }
        if queue_full.load(Ordering::Relaxed) {
            break Err(anyhow!("ASR 音频缓冲溢出"));
        }
        if stop.is_cancelled() {
            drop(stream);
            while let Ok(samples) = input.try_recv() {
                consume(samples);
            }
            resampler.flush(emit);
            break if queue_full.load(Ordering::Relaxed) {
                Err(anyhow!("ASR 音频缓冲溢出"))
            } else {
                Ok(())
            };
        }
        match input.recv_timeout(Duration::from_millis(15)) {
            Ok(samples) => consume(samples),
            Err(sync::RecvTimeoutError::Timeout) => {}
            Err(sync::RecvTimeoutError::Disconnected) => break Err(anyhow!("麦克风流已断开")),
        }
    };
    drop(mute);
    drop(output);
    if cfg.sound && !cancel.is_cancelled() && result.is_ok() {
        platform::cue(false);
    }
    result
}

#[cfg(windows)]
mod platform {
    use anyhow::{Context, Result};
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::RPC_E_CHANGED_MODE,
            Media::Audio::{
                eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
                MMDeviceEnumerator, PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC,
            },
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
            },
        },
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    pub struct MuteGuard {
        endpoint: IAudioEndpointVolume,
        changed: bool,
        _com: ComGuard,
    }
    impl MuteGuard {
        pub fn new() -> Result<Self> {
            unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let owns_com = if hr.is_ok() {
                    true
                } else if hr == RPC_E_CHANGED_MODE {
                    false
                } else {
                    hr.ok().context("无法初始化 Core Audio")?;
                    true
                };
                let com = ComGuard(owns_com);
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .context("无法读取系统播放设备")?;
                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .context("找不到默认播放设备")?;
                let endpoint: IAudioEndpointVolume = device
                    .Activate(CLSCTX_ALL, None)
                    .context("无法读取系统静音状态")?;
                let changed = !endpoint.GetMute()?.as_bool();
                if changed {
                    endpoint.SetMute(true, std::ptr::null())?;
                }
                Ok(Self {
                    endpoint,
                    changed,
                    _com: com,
                })
            }
        }
    }
    impl Drop for MuteGuard {
        fn drop(&mut self) {
            if self.changed {
                for _ in 0..3 {
                    if unsafe { self.endpoint.SetMute(false, std::ptr::null()) }.is_ok() {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
    }

    pub fn cue(start: bool) {
        let rate = 16_000u32;
        let samples = 720u32;
        let bytes = samples * 2;
        let mut wave = Vec::with_capacity(44 + bytes as usize);
        wave.extend(b"RIFF");
        wave.extend((36 + bytes).to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(rate.to_le_bytes());
        wave.extend((rate * 2).to_le_bytes());
        wave.extend(2u16.to_le_bytes());
        wave.extend(16u16.to_le_bytes());
        wave.extend(b"data");
        wave.extend(bytes.to_le_bytes());
        let frequency = if start { 660.0 } else { 440.0 };
        for i in 0..samples {
            let phase = i as f64 / samples as f64;
            let envelope = (std::f64::consts::PI * phase).sin();
            let sine = (std::f64::consts::TAU * frequency * i as f64 / rate as f64).sin();
            wave.extend(((sine * envelope * 3400.0) as i16).to_le_bytes());
        }
        unsafe {
            let _ = PlaySoundW(
                PCWSTR(wave.as_ptr().cast()),
                None,
                SND_MEMORY | SND_SYNC | SND_NODEFAULT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_stereo_48khz_to_signed_mono_packets() {
        let mut filter = Resampler::new(48000);
        let mut packets = Vec::new();
        let mut meter = Vec::new();
        for i in 0..4800 {
            let left = if i < 2400 { 0.75 } else { -0.75 };
            let right = if i < 2400 { 0.25 } else { -0.25 };
            filter.push((left + right) / 2.0, |p| packets.push(p), |v| meter.push(v));
        }
        assert_eq!(packets.len(), 1);
        let pcm = &packets[0];
        assert_eq!(pcm.len(), PACKET_BYTES);
        assert!(pcm
            .chunks_exact(2)
            .take(800)
            .all(|x| x == 16384i16.to_le_bytes()));
        assert!(pcm
            .chunks_exact(2)
            .skip(800)
            .all(|x| x == (-16384i16).to_le_bytes()));
        assert_eq!(meter, vec![0.5]);
    }

    #[test]
    fn fractional_rate_keeps_packet_boundaries_and_pads_final_packet() {
        let mut filter = Resampler::new(44100);
        let mut packets = Vec::new();
        for _ in 0..4413 {
            filter.push(0.25, |p| packets.push(p), |_| {});
        }
        filter.flush(|p| packets.push(p));
        assert_eq!(packets.len(), 2);
        assert_eq!(&packets[1][..2], &8192i16.to_le_bytes());
        assert!(packets[1][2..].iter().all(|&x| x == 0));
    }
}
