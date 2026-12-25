//! Hears when somebody says the words that wake the assistant. All of it happens on this PC: sound goes in, and only
//! "it was said" comes out.

pub mod features;
pub mod model;

use features::{Features, COUNT};
use model::Model;
use std::collections::VecDeque;

/// Words to listen for: a model, and how sure it has to be.
pub struct Words {
    pub name: &'static str,
    pub model: &'static [u8],
    /// 0 to 1, as the average of the last `over` answers of the model.
    pub sure: f32,
    pub over: usize,
}

/// By Kevin Ahrendt, from microWakeWord (Apache-2.0); the numbers are the ones that come with it.
pub const OKAY_NABU: Words = Words { name: "Okay Nabu", model: include_bytes!("../../../assets/okay_nabu.tflite"), sure: 0.85, over: 5 };

/// The first answers of a model that has not heard anything yet do not count.
const WARM_UP: usize = 25;

pub struct Ear {
    words: &'static Words,
    features: Features,
    model: Model,
    /// Steps that wait until there are enough for the model.
    heard: Vec<u16>,
    last: VecDeque<f32>,
    answers: usize,
}

impl Ear {
    pub fn new(words: &'static Words) -> Option<Ear> {
        Some(Ear { words, features: Features::default(), model: Model::read(words.model)?, heard: vec![], last: VecDeque::new(), answers: 0 })
    }

    /// Takes sound in (16 kHz); true when the words were just said. After that it starts over.
    pub fn hear(&mut self, sound: &[i16]) -> bool {
        let Ear { words, features, model, heard, last, answers } = self;
        let mut said = false;
        let need = model.steps() * COUNT;
        features.hear(sound, |step| {
            heard.extend_from_slice(step);
            if heard.len() < need {
                return;
            }
            last.push_back(model.run(heard));
            heard.clear();
            *answers += 1;
            if last.len() > words.over {
                last.pop_front();
            }
            said |= *answers > WARM_UP && last.len() == words.over && last.iter().sum::<f32>() / words.over as f32 > words.sure;
        });
        if said {
            self.reset();
        }
        said
    }

    /// Forgets everything it heard.
    pub fn reset(&mut self) {
        self.features.reset();
        self.model.reset();
        self.heard.clear();
        self.last.clear();
        self.answers = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::wake::features::RATE;

    #[test]
    fn a_file_that_is_no_model_is_refused() {
        let good = OKAY_NABU.model;
        assert!(Model::read(good).is_some());
        assert!(Model::read(&[]).is_none());
        assert!(Model::read(b"not a model at all, only words").is_none());
        // cut off, and broken in many places: refused or read, but never a crash
        for n in (0..good.len()).step_by(997) {
            let _ = Model::read(&good[..n]);
        }
        let mut bad = good.to_vec();
        for i in 0..4000 {
            let at = (i * 7919) % bad.len();
            let was = bad[at];
            bad[at] = was.wrapping_add(1 + (i % 255) as u8);
            if let Some(mut m) = Model::read(&bad) {
                if m.steps() == 3 {
                    m.run(&[300; 3 * COUNT]);
                }
            }
            bad[at] = was;
        }
    }

    /// The sound of a WAV file.
    fn sound(wav: &[u8]) -> Vec<i16> {
        let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        wav[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    #[test]
    fn the_words_wake_it_once() {
        let mut said = vec![0; RATE];
        said.extend(sound(include_bytes!("../../../tests/data/okay_nabu.wav")));
        said.extend(vec![0; RATE]);
        let mut ear = Ear::new(&OKAY_NABU).unwrap();
        // (in the pieces of the microphone thread)
        assert_eq!(said.chunks(1280).filter(|c| ear.hear(c)).count(), 1);
        ear.reset();
        // backwards it is nothing
        said.reverse();
        assert_eq!(said.chunks(1280).filter(|c| ear.hear(c)).count(), 0);
    }

    #[test]
    fn noise_does_not_wake_it() {
        let mut ear = Ear::new(&OKAY_NABU).unwrap();
        let mut x = 1u32;
        for _ in 0..200 {
            let sound: Vec<i16> = (0..1600)
                .map(|_| {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    (x >> 20) as i16 - 2048
                })
                .collect();
            assert!(!ear.hear(&sound));
        }
    }

    /// Checks against recordings and the answers of TensorFlow Lite itself, when they are there:
    /// `WAKE_CHECK=<folder with *.wav and ref.json> cargo test wake -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn the_same_as_tensorflow() {
        let dir = std::env::var("WAKE_CHECK").unwrap();
        let want: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{dir}/ref.json")).unwrap()).unwrap();
        for (file, want) in want.as_object().unwrap() {
            let wav = std::fs::read(format!("{dir}/{file}")).unwrap();
            let mut pcm = vec![0i16; 16000];
            pcm.extend(sound(&wav));
            pcm.extend(vec![0i16; 16000]);
            let (mut f, mut m) = (Features::default(), Model::read(OKAY_NABU.model).unwrap());
            let mut steps = vec![];
            f.hear(&pcm, |s| steps.push(*s));
            let sum: u64 = steps.iter().flatten().map(|v| *v as u64).sum();
            let since = std::time::Instant::now();
            let probs: Vec<i64> = steps.chunks_exact(3).map(|c| (m.run(c.as_flattened()) * 256.0).round() as i64).collect();
            let took = since.elapsed();
            let theirs: Vec<i64> = want["probs"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            let far = probs.iter().zip(&theirs).map(|(a, b)| (a - b).abs()).max().unwrap();
            println!("{file}: {} steps (theirs {}), sum {sum} (theirs {}), furthest answer {far}, {took:?} for {} runs", steps.len(), want["n"], want["sum"], probs.len());
            assert_eq!(steps.len() as u64, want["n"].as_u64().unwrap());
            assert!(far <= 12);
            let mut ear = Ear::new(&OKAY_NABU).unwrap();
            let said = pcm.chunks(160).filter(|c| ear.hear(c)).count();
            assert_eq!(
                said,
                match file.as_str() {
                    "nabu3.wav" => 2,
                    f => f.starts_with("nabu") as usize,
                },
                "{file}"
            );
        }
    }
}
