//! Real-time WASAPI loopback bass/beat analyzer for beat-reactive animated backgrounds.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Serialize)]
pub struct BeatFrame {
    pub bass: f32,
    pub beat: f32,
    pub energy: f32,
}

#[tauri::command]
pub fn set_visualizer_active(app: AppHandle, active: bool) {
    ACTIVE.store(active, Ordering::SeqCst);
    if active && RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        std::thread::Builder::new()
            .name("nocturne-beat-viz".into())
            .spawn(move || {
                run_loop(app);
                RUNNING.store(false, Ordering::SeqCst);
            })
            .ok();
    }
}

#[cfg(target_os = "windows")]
fn run_loop(app: AppHandle) {
    while ACTIVE.load(Ordering::SeqCst) {
        if let Err(err) = run_wasapi_session(&app) {
            tracing::debug!(error = %err, "beat visualizer session ended");
            if !ACTIVE.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn run_loop(_app: AppHandle) {}

#[cfg(target_os = "windows")]
fn run_wasapi_session(app: &AppHandle) -> Result<(), String> {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        struct CoGuard;
        impl Drop for CoGuard {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        let _co = CoGuard;

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("enumerator: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("endpoint: {e}"))?;
        let audio_client: IAudioClient =
            device.Activate(CLSCTX_ALL, None).map_err(|e| format!("activate: {e}"))?;
        let pwfx = audio_client.GetMixFormat().map_err(|e| format!("mix format: {e}"))?;
        struct WfxGuard(*mut WAVEFORMATEX);
        impl Drop for WfxGuard {
            fn drop(&mut self) {
                unsafe { CoTaskMemFree(Some(self.0 as *const _)) };
            }
        }
        let _wfx_guard = WfxGuard(pwfx);

        let wfx: &WAVEFORMATEX = &*pwfx;
        let sample_rate = wfx.nSamplesPerSec.max(1) as f32;
        let channels = wfx.nChannels.max(1) as usize;
        let bits = wfx.wBitsPerSample;

        // 200ms shared loopback buffer.
        audio_client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                pwfx,
                None,
            )
            .map_err(|e| format!("init: {e}"))?;
        let capture: IAudioCaptureClient =
            audio_client.GetService().map_err(|e| format!("capture service: {e}"))?;
        audio_client.Start().map_err(|e| format!("start: {e}"))?;

        // Cascaded 2-pole low-pass (~95 Hz, -12 dB/oct) so only sub-bass & kicks drive the surge.
        let rc = 1.0 / (2.0 * std::f32::consts::PI * 95.0);
        let dt = 1.0 / sample_rate;
        let lp_alpha = dt / (rc + dt);

        let mut lp1 = 0.0f32;
        let mut lp2 = 0.0f32;
        let mut bass_avg = 0.04f32;
        let mut beat_env = 0.0f32;
        let mut bass_env = 0.0f32;
        let mut energy_env = 0.0f32;
        let mut last_emit = Instant::now();
        let emit_interval = Duration::from_millis(33);

        while ACTIVE.load(Ordering::SeqCst) {
            let packet_size = match capture.GetNextPacketSize() {
                Ok(n) => n,
                Err(e) => {
                    let _ = audio_client.Stop();
                    return Err(format!("packet size: {e}"));
                }
            };
            if packet_size == 0 {
                // Decay smoothly toward zero during silence so background returns to calm drift.
                if last_emit.elapsed() >= emit_interval {
                    beat_env *= 0.80;
                    bass_env *= 0.86;
                    energy_env *= 0.86;
                    if beat_env > 0.002 || bass_env > 0.002 || energy_env > 0.002 {
                        let _ = app.emit(
                            "audio-beat",
                            BeatFrame { bass: bass_env, beat: beat_env, energy: energy_env },
                        );
                    }
                    last_emit = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(12));
                continue;
            }

            let mut p_data = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if capture.GetBuffer(&mut p_data, &mut frames, &mut flags, None, None).is_err() {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }

            let is_silent = (flags & 0x01) != 0;
            let mut sum_sq = 0.0f32;
            let mut bass_sq = 0.0f32;
            let count = frames as usize;

            if !is_silent && count > 0 && !p_data.is_null() {
                if bits == 32 {
                    let slice = std::slice::from_raw_parts(p_data as *const f32, count * channels);
                    for ch_frame in slice.chunks_exact(channels) {
                        let mono = if channels >= 2 {
                            (ch_frame[0] + ch_frame[1]) * 0.5
                        } else {
                            ch_frame[0]
                        };
                        lp1 += lp_alpha * (mono - lp1);
                        lp2 += lp_alpha * (lp1 - lp2);
                        sum_sq += mono * mono;
                        bass_sq += lp2 * lp2;
                    }
                } else if bits == 16 {
                    let slice = std::slice::from_raw_parts(p_data as *const i16, count * channels);
                    for ch_frame in slice.chunks_exact(channels) {
                        let mono = if channels >= 2 {
                            (ch_frame[0] as f32 + ch_frame[1] as f32) * (0.5 / 32768.0)
                        } else {
                            ch_frame[0] as f32 / 32768.0
                        };
                        lp1 += lp_alpha * (mono - lp1);
                        lp2 += lp_alpha * (lp1 - lp2);
                        sum_sq += mono * mono;
                        bass_sq += lp2 * lp2;
                    }
                }
            }

            let _ = capture.ReleaseBuffer(frames);

            if count > 0 {
                let rms = (sum_sq / count as f32).sqrt();
                let bass_rms = (bass_sq / count as f32).sqrt();

                // Track rolling bass baseline to isolate beat transients (kicks / drops).
                bass_avg = bass_avg * 0.96 + bass_rms * 0.04;
                let ratio = if bass_avg > 0.004 { bass_rms / bass_avg } else { 0.0 };
                let raw_beat = ((ratio - 1.15) * 1.45).clamp(0.0, 1.0);
                let raw_bass = (bass_rms * 4.5).clamp(0.0, 1.0);
                let raw_energy = (rms * 3.5).clamp(0.0, 1.0);

                beat_env = if raw_beat > beat_env {
                    beat_env * 0.35 + raw_beat * 0.65
                } else {
                    beat_env * 0.82 + raw_beat * 0.18
                };
                bass_env = bass_env * 0.72 + raw_bass * 0.28;
                energy_env = energy_env * 0.75 + raw_energy * 0.25;
            }

            if last_emit.elapsed() >= emit_interval {
                let _ = app.emit(
                    "audio-beat",
                    BeatFrame { bass: bass_env, beat: beat_env, energy: energy_env },
                );
                last_emit = Instant::now();
            }
        }

        let _ = audio_client.Stop();
        Ok(())
    }
}
