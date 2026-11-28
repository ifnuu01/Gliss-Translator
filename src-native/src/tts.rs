//! Non-blocking Windows SAPI5 (`ISpVoice`) text-to-speech helper.

use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use std::thread;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};

struct SpeechRequest {
    text: String,
    _lang: String,
}

struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    fn init_sta() -> Result<Self, windows::core::Error> {
        // SAFETY: Initializes COM STA on the dedicated SAPI5 worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(windows::core::Error::from(hr))
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balances a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn sanitize_speech_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(2000).collect())
}

fn speak_on_worker(req: &SpeechRequest, voice_cache: &mut Option<ISpVoice>) {
    if voice_cache.is_none() {
        // SAFETY: COM STA is initialized on this worker thread; creates SAPI5 SpVoice.
        if let Ok(voice) = unsafe { CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL) } {
            *voice_cache = Some(voice);
        }
    }

    let Some(voice) = voice_cache.as_ref() else {
        return;
    };

    let wide: Vec<u16> = req.text.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    // SAFETY: `wide` is NUL-terminated UTF-16 and lives across the synchronous `Speak` setup call.
    if unsafe { voice.Speak(PCWSTR(wide.as_ptr()), flags, None) }.is_err() {
        // Drop cached COM proxy so subsequent calls can re-instantiate cleanly if SAPI restarted.
        *voice_cache = None;
    }
}

fn speech_sender() -> Option<&'static Sender<SpeechRequest>> {
    static SENDER: OnceLock<Option<Sender<SpeechRequest>>> = OnceLock::new();
    SENDER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel::<SpeechRequest>();
            let spawned = thread::Builder::new()
                .name("glossa-native-tts".to_owned())
                .spawn(move || {
                    let Ok(_com) = ComApartmentGuard::init_sta() else {
                        return;
                    };
                    let mut voice_cache: Option<ISpVoice> = None;
                    while let Ok(req) = rx.recv() {
                        speak_on_worker(&req, &mut voice_cache);
                    }
                    drop(voice_cache);
                });
            spawned.ok().map(|_| tx)
        })
        .as_ref()
}

/// Speaks `text` asynchronously using Windows SAPI5 `ISpVoice`, interrupting prior playback.
///
/// Returns `false` if `text` is blank or the background worker could not start.
pub fn speak_text(text: &str, lang: &str) -> bool {
    let Some(cleaned) = sanitize_speech_text(text) else {
        return false;
    };
    let Some(tx) = speech_sender() else {
        return false;
    };
    tx.send(SpeechRequest {
        text: cleaned,
        _lang: lang.to_owned(),
    })
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_speech_text_rejects_blank_and_bounds_length() {
        assert_eq!(sanitize_speech_text(""), None);
        assert_eq!(sanitize_speech_text("   \n\t "), None);
        assert_eq!(sanitize_speech_text("  hello  "), Some("hello".to_owned()));

        let long_input = "a".repeat(2500);
        let sanitized = sanitize_speech_text(&long_input).expect("non-empty");
        assert_eq!(sanitized.chars().count(), 2000);
    }

    #[test]
    fn speak_text_rejects_empty_without_spawning() {
        assert!(!speak_text("   ", "en-US"));
    }
}
