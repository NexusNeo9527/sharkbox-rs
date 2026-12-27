use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tracing::{debug, info, warn};
use windows::core::GUID;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

/// Standard `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` GUID (`{00000003-0000-0010-8000-00aa00389b71}`).
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID::from_values(
    0x0000_0003,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71],
);

const FFT_SIZE: usize = 512;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
/// Silence threshold matching official `CAudioSpectrumMonitor` (`rms_i16 <= 100.0`).
const SILENCE_RMS_I16_THRESHOLD: f32 = 100.0;

/// Iterative radix-2 Cooley-Tukey FFT on power-of-two real/imag arrays.
fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!(n.is_power_of_two());

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Butterfly stages
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / (len as f32);
        let wlen_r = angle.cos();
        let wlen_i = angle.sin();
        for start in (0..n).step_by(len) {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let u_idx = start + k;
                let v_idx = u_idx + half;
                let tr = re[v_idx] * wr - im[v_idx] * wi;
                let ti = re[v_idx] * wi + im[v_idx] * wr;
                re[v_idx] = re[u_idx] - tr;
                im[v_idx] = im[u_idx] - ti;
                re[u_idx] += tr;
                im[u_idx] += ti;
                let next_wr = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = next_wr;
            }
        }
        len <<= 1;
    }
}

/// Computes an RGB audio-sync intensity level (`0..=100`) from normalized mono samples (`-1.0..=1.0`).
///
/// Mirrors official `CAudioSpectrumMonitor` silence gating (`rms_i16 <= 100`) and uses a
/// Hann-windowed 512-point FFT combining bass/mid/high band energy with RMS compression.
pub fn compute_spectrum_level_from_mono(samples: &[f32], sensitivity: f32) -> u8 {
    if samples.len() < 16 {
        return 0;
    }
    let sens = sensitivity.clamp(0.25, 3.0);

    // RMS silence gate on i16-equivalent scale
    let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    if rms * 32768.0 <= SILENCE_RMS_I16_THRESHOLD {
        return 0;
    }

    let take = samples.len().min(FFT_SIZE);
    let mut re = [0.0f32; FFT_SIZE];
    let mut im = [0.0f32; FFT_SIZE];
    let denom = (take.saturating_sub(1)).max(1) as f32;
    for (i, &s) in samples.iter().take(take).enumerate() {
        let hann = 0.5 * (1.0 - (2.0 * PI * (i as f32) / denom).cos());
        re[i] = s * hann;
    }
    fft_radix2(&mut re, &mut im);

    let half = FFT_SIZE / 2;
    let mut peak = 0.0f32;
    for k in 1..half {
        let mag = (re[k] * re[k] + im[k] * im[k]).sqrt() / (take as f32 * 0.5);
        // Weight bass/mid slightly higher for musical responsiveness
        let weight = if k <= 16 {
            1.25
        } else if k <= 64 {
            1.0
        } else {
            0.75
        };
        let v = mag * weight;
        if v > peak {
            peak = v;
        }
    }

    let energy = (0.6 * peak + 0.4 * rms) * sens;
    // Mild log-like curve so quiet and loud music both animate cleanly
    let mapped = (energy.clamp(0.0, 2.0) * 12.0).ln_1p() / (1.0f32 + 12.0).ln() * 100.0;
    mapped.round().clamp(1.0, 100.0) as u8
}

/// Convenience helper converting interleaved stereo 16-bit PCM samples to a `0..=100` level.
pub fn compute_spectrum_level_from_pcm16_stereo(samples: &[i16], sensitivity: f32) -> u8 {
    if samples.len() < 2 {
        return 0;
    }
    let mut mono = Vec::with_capacity(samples.len() / 2);
    for pair in samples.chunks_exact(2) {
        let l = pair[0] as f32 / 32768.0;
        let r = pair[1] as f32 / 32768.0;
        mono.push((l + r) * 0.5);
    }
    compute_spectrum_level_from_mono(&mono, sensitivity)
}

unsafe fn is_ieee_float_format(fmt: *const WAVEFORMATEX) -> bool {
    let tag = (*fmt).wFormatTag;
    if tag == WAVE_FORMAT_IEEE_FLOAT {
        return (*fmt).wBitsPerSample == 32;
    }
    if tag == WAVE_FORMAT_EXTENSIBLE_TAG
        && (*fmt).cbSize as usize >= std::mem::size_of::<WAVEFORMATEXTENSIBLE>() - std::mem::size_of::<WAVEFORMATEX>()
    {
        let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
        let sub = ext.SubFormat;
        return sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && (*fmt).wBitsPerSample == 32;
    }
    false
}

unsafe fn decode_capture_to_mono(
    data: *const u8,
    frames: usize,
    channels: usize,
    is_float: bool,
    bits: u16,
    out: &mut Vec<f32>,
) {
    out.clear();
    if channels == 0 || frames == 0 || data.is_null() {
        return;
    }
    out.reserve(frames);
    if is_float && bits == 32 {
        let byte_step = 4usize;
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..channels {
                let off = (f * channels + c) * byte_step;
                let sample = std::ptr::read_unaligned(data.add(off) as *const f32);
                if sample.is_finite() {
                    sum += sample;
                }
            }
            out.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
    } else if !is_float && bits == 16 {
        let byte_step = 2usize;
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..channels {
                let off = (f * channels + c) * byte_step;
                let sample = std::ptr::read_unaligned(data.add(off) as *const i16);
                sum += sample as f32 / 32768.0;
            }
            out.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
    } else if !is_float && bits == 24 {
        let byte_step = 3usize;
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..channels {
                let off = (f * channels + c) * byte_step;
                let b0 = *data.add(off) as i32;
                let b1 = *data.add(off + 1) as i32;
                let b2 = *data.add(off + 2) as i32;
                // Sign-extend 24-bit little-endian signed integer
                let raw = ((b2 << 24) | (b1 << 16) | (b0 << 8)) >> 8;
                sum += raw as f32 / 8_388_608.0;
            }
            out.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
    } else if !is_float && bits == 32 {
        let byte_step = 4usize;
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..channels {
                let off = (f * channels + c) * byte_step;
                let sample = std::ptr::read_unaligned(data.add(off) as *const i32);
                sum += sample as f32 / 2_147_483_648.0;
            }
            out.push((sum / channels as f32).clamp(-1.0, 1.0));
        }
    }
}

/// Native Windows WASAPI Loopback audio spectrum monitor.
///
/// Captures default system render audio in shared loopback mode without external libraries
/// and publishes a smoothed `0..=100` level for `IssueAudioSpectrumLevel (0x15)`.
pub struct AudioSpectrumMonitor {
    level: Arc<AtomicU8>,
    sensitivity_x100: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioSpectrumMonitor {
    pub fn start(sensitivity: f32) -> Self {
        let level = Arc::new(AtomicU8::new(0));
        let sens_u32 = (sensitivity.clamp(0.25, 3.0) * 100.0).round() as u32;
        let sensitivity_x100 = Arc::new(AtomicU32::new(sens_u32));
        let stop = Arc::new(AtomicBool::new(false));

        let level_bg = Arc::clone(&level);
        let sens_bg = Arc::clone(&sensitivity_x100);
        let stop_bg = Arc::clone(&stop);

        let thread = thread::Builder::new()
            .name("bs-wasapi-loopback".into())
            .spawn(move || {
                unsafe {
                    let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let need_uninit = hr_init.is_ok();
                    while !stop_bg.load(Ordering::Relaxed) {
                        if let Err(e) = run_wasapi_loop(&level_bg, &sens_bg, &stop_bg) {
                            warn!(err = %e, "WASAPI loopback monitor interrupted; retrying in 1s");
                            level_bg.store(0, Ordering::Relaxed);
                            for _ in 0..10 {
                                if stop_bg.load(Ordering::Relaxed) {
                                    break;
                                }
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
                    }
                    level_bg.store(0, Ordering::Relaxed);
                    if need_uninit {
                        CoUninitialize();
                    }
                }
            })
            .ok();

        Self {
            level,
            sensitivity_x100,
            stop,
            thread,
        }
    }

    pub fn current_level(&self) -> u8 {
        self.level.load(Ordering::Relaxed)
    }

    pub fn set_sensitivity(&self, sensitivity: f32) {
        let sens_u32 = (sensitivity.clamp(0.25, 3.0) * 100.0).round() as u32;
        self.sensitivity_x100.store(sens_u32, Ordering::Relaxed);
    }
}

impl Drop for AudioSpectrumMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(th) = self.thread.take() {
            let _ = th.join();
        }
    }
}

unsafe fn run_wasapi_loop(
    level: &AtomicU8,
    sensitivity_x100: &AtomicU32,
    stop: &AtomicBool,
) -> windows::core::Result<()> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let mix_fmt = audio_client.GetMixFormat()?;
    if mix_fmt.is_null() {
        return Ok(());
    }

    let channels = (*mix_fmt).nChannels as usize;
    let bits = (*mix_fmt).wBitsPerSample;
    let is_float = is_ieee_float_format(mix_fmt);
    let sample_rate = (*mix_fmt).nSamplesPerSec;

    // 50ms shared loopback buffer (in 100ns units)
    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        500_000,
        0,
        mix_fmt,
        None,
    );
    CoTaskMemFree(Some(mix_fmt as *const _));
    init_res?;

    let capture_client: IAudioCaptureClient = audio_client.GetService()?;
    audio_client.Start()?;
    info!(
        sample_rate,
        channels,
        bits,
        is_float,
        "WASAPI loopback audio spectrum monitor started"
    );

    let mut mono_buf = Vec::with_capacity(2048);
    let mut smoothed = 0.0f32;

    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(25));
        let mut latest_raw: Option<u8> = None;

        loop {
            let pkt_len = capture_client.GetNextPacketSize()?;
            if pkt_len == 0 {
                break;
            }
            let mut data_ptr = std::ptr::null_mut();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            capture_client.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)?;
            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || num_frames == 0 {
                latest_raw = Some(0);
            } else {
                decode_capture_to_mono(
                    data_ptr,
                    num_frames as usize,
                    channels,
                    is_float,
                    bits,
                    &mut mono_buf,
                );
                let sens = sensitivity_x100.load(Ordering::Relaxed) as f32 / 100.0;
                latest_raw = Some(compute_spectrum_level_from_mono(&mono_buf, sens));
            }
            let _ = capture_client.ReleaseBuffer(num_frames);
        }

        if let Some(target) = latest_raw {
            let t = target as f32;
            // Fast attack, smooth decay
            smoothed = if t > smoothed {
                smoothed * 0.25 + t * 0.75
            } else {
                smoothed * 0.70 + t * 0.30
            };
            let out = if smoothed < 0.8 {
                0
            } else {
                smoothed.round().clamp(1.0, 100.0) as u8
            };
            level.store(out, Ordering::Relaxed);
        } else {
            // No new audio packets (idle render endpoint) -> gentle decay to 0
            smoothed *= 0.75;
            let out = if smoothed < 1.0 { 0 } else { smoothed.round() as u8 };
            level.store(out, Ordering::Relaxed);
        }
    }

    let _ = audio_client.Stop();
    debug!("WASAPI loopback audio spectrum monitor stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_returns_zero() {
        let zeros = vec![0.0f32; 512];
        assert_eq!(compute_spectrum_level_from_mono(&zeros, 1.0), 0);
        let quiet = vec![0.001f32; 512]; // rms_i16 ~= 32.7 <= 100
        assert_eq!(compute_spectrum_level_from_mono(&quiet, 1.0), 0);
        let pcm_quiet = vec![0i16; 1024];
        assert_eq!(compute_spectrum_level_from_pcm16_stereo(&pcm_quiet, 1.0), 0);
    }

    #[test]
    fn sine_wave_produces_monotonic_levels_and_scales_with_sensitivity() {
        let make_sine = |amp: f32| -> Vec<f32> {
            (0..512)
                .map(|i| amp * (2.0 * PI * 440.0 * (i as f32) / 48000.0).sin())
                .collect()
        };
        let low = compute_spectrum_level_from_mono(&make_sine(0.05), 1.0);
        let mid = compute_spectrum_level_from_mono(&make_sine(0.25), 1.0);
        let high = compute_spectrum_level_from_mono(&make_sine(0.80), 1.0);
        assert!(low > 0 && low <= 100, "low={low}");
        assert!(mid > low, "mid={mid} should exceed low={low}");
        assert!(high > mid, "high={high} should exceed mid={mid}");

        let boosted = compute_spectrum_level_from_mono(&make_sine(0.15), 2.0);
        let base = compute_spectrum_level_from_mono(&make_sine(0.15), 1.0);
        assert!(boosted >= base, "boosted={boosted} should be >= base={base}");
    }
}
