#![cfg(test)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use ai_media::adapters::stt::{FakeStt, ScriptedStt, SttEngine, SttOptions, words_for};
use ai_media::adapters::whisper_local::{WhisperLocal, WhisperSettings};
use ai_media::domain::codes::{JobCode, ProviderError};
use ai_media::domain::transcript::{Transcript, Word};
use test_support::temp_dir::TempDir;

fn options() -> SttOptions {
    SttOptions {
        language: "en".to_owned(),
        model: "medium.en".to_owned(),
    }
}

fn word(text: &str, start_ms: u64, end_ms: u64, confidence: f32) -> Word {
    Word {
        text: text.to_owned(),
        start_ms,
        end_ms,
        confidence,
    }
}

fn transcript(words: Vec<Word>, duration_ms: u64) -> Transcript {
    Transcript {
        language: "en".to_owned(),
        duration_ms,
        words,
        provider: "fake".to_owned(),
        model: "m".to_owned(),
    }
}

/// What every caller may rely on, whichever engine made the transcript.
fn assert_usable(transcript: &Transcript) {
    assert!(!transcript.words.is_empty());
    let mut previous = 0;
    for word in &transcript.words {
        assert!(!word.text.trim().is_empty());
        assert!(word.start_ms <= word.end_ms);
        assert!(word.start_ms >= previous);
        assert!((0.0..=1.0).contains(&word.confidence));
        previous = word.start_ms;
    }
}

#[tokio::test]
async fn f01_r07_fake_stt_returns_words_with_start_end_and_confidence() {
    let result = words_for(&FakeStt, Path::new("/does/not/exist.wav"), &options())
        .await
        .unwrap();
    assert_usable(&result);
    assert_eq!(result.words.len(), 9);
    assert_eq!(result.words[1].start_ms - result.words[0].start_ms, 300);
    assert_eq!(result.provider, "fake");
    assert_eq!(result.model, "medium.en");
    assert_eq!(result.words[0].confidence, 0.9);
}

async fn validated(bad: Transcript) -> Result<Transcript, ProviderError> {
    words_for(&ScriptedStt::new(vec![Ok(bad)]), Path::new("x"), &options()).await
}

#[tokio::test]
async fn f01_r07_transcript_validation_rejects_bad_engine_output() {
    let stt_failed = ProviderError::permanent(JobCode::SttFailed);
    let cases = [
        transcript(
            vec![word("b", 500, 600, 0.9), word("a", 100, 200, 0.9)],
            10_000,
        ),
        transcript(vec![word("a", 500, 400, 0.9)], 10_000),
        transcript(vec![word("a", 100, 200, 1.2)], 10_000),
        transcript(vec![word("a", 100, 200, -0.1)], 10_000),
        transcript(vec![word("  ", 100, 200, 0.9)], 10_000),
        transcript((0..200_001).map(|_| word("w", 0, 0, 0.5)).collect(), 10_000),
    ];
    for (index, bad) in cases.into_iter().enumerate() {
        assert_eq!(
            validated(bad).await.unwrap_err(),
            stt_failed,
            "case {index}"
        );
    }
    let past_the_end = transcript(vec![word("a", 9_000, 12_500, 0.9)], 10_000);
    let clamped = validated(past_the_end).await.unwrap();
    assert_eq!(clamped.words[0].end_ms, 10_000);
    let at_the_limit = transcript((0..200_000).map(|_| word("w", 0, 0, 0.5)).collect(), 10_000);
    assert!(validated(at_the_limit).await.is_ok());
    let engine_error = ScriptedStt::new(vec![Err(ProviderError::retryable(JobCode::SttTimeout))]);
    let error = words_for(&engine_error, Path::new("x"), &options())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::retryable(JobCode::SttTimeout));
}

struct Scripts {
    dir: TempDir,
}

impl Scripts {
    fn new() -> Self {
        Self {
            dir: TempDir::new("ai-media-stt").unwrap(),
        }
    }

    fn audio(&self, name: &str) -> PathBuf {
        self.dir.write(name, "audio").unwrap()
    }

    /// An adapter that runs `sh <script>`, so no file needs the executable bit.
    fn engine(&self, script: &str, timeout: Duration) -> WhisperLocal {
        let file = self.dir.write("engine.sh", script).unwrap();
        WhisperLocal::new(&WhisperSettings {
            command: format!("sh {}", file.display()),
            models_dir: self.dir.path().join("models"),
            timeout,
        })
        .unwrap()
    }
}

const GOOD: &str = r#"printf '%s' '{"language": "en", "duration_s": 9.5, "words": [
  {"text": "Hello", "start_s": 0.52, "end_s": 0.9249, "probability": 0.93},
  {"text": "world", "start_s": 1.0, "end_s": 1.4, "probability": 1.0}]}'
"#;

#[tokio::test]
async fn f01_r07_command_adapter_turns_seconds_into_ms_and_probability_into_confidence() {
    let scripts = Scripts::new();
    let audio = scripts.audio("clip.wav");
    let engine = scripts.engine(GOOD, Duration::from_secs(20));
    let result = words_for(&engine, &audio, &options()).await.unwrap();
    assert_usable(&result);
    assert_eq!(result.provider, "whisper_local");
    assert_eq!(result.model, "medium.en");
    assert_eq!(result.language, "en");
    assert_eq!(result.duration_ms, 9_500);
    assert_eq!(
        (result.words[0].start_ms, result.words[0].end_ms),
        (520, 925)
    );
    assert_eq!(result.words[0].confidence, 0.93);
    assert_eq!(result.words[1].text, "world");
    assert_eq!(result.words[1].confidence, 1.0);
}

#[tokio::test]
async fn f01_r07_command_adapter_errors_timeout_and_environment() {
    let scripts = Scripts::new();
    let audio = scripts.audio("clip.wav");
    let run = |script: &str, timeout: Duration| {
        let engine = scripts.engine(script, timeout);
        let audio = audio.clone();
        async move { words_for(&engine, &audio, &options()).await }
    };
    let long = Duration::from_secs(20);

    let failed = run("echo SECRET-STDERR-TEXT >&2\nexit 1\n", long)
        .await
        .unwrap_err();
    assert_eq!(failed, ProviderError::retryable(JobCode::SttFailed));
    let garbage = run("echo 'not json'\n", long).await.unwrap_err();
    assert_eq!(garbage, ProviderError::permanent(JobCode::SttFailed));
    let wrong_shape = run("echo '{\"words\": 1}'\n", long).await.unwrap_err();
    assert_eq!(wrong_shape, ProviderError::permanent(JobCode::SttFailed));
    let negative = run(
        "echo '{\"language\":\"en\",\"duration_s\":5,\"words\":[{\"text\":\"a\",\"start_s\":-1,\"end_s\":1,\"probability\":0.5}]}'\n",
        long,
    )
    .await
    .unwrap_err();
    assert_eq!(negative, ProviderError::permanent(JobCode::SttFailed));
    let too_much = run("yes | head -c 40000000\n", long).await.unwrap_err();
    assert_eq!(too_much, ProviderError::permanent(JobCode::SttFailed));
    let missing = scripts
        .engine(GOOD, long)
        .transcribe(&scripts.dir.path().join("nope.wav"), &options())
        .await
        .unwrap_err();
    assert_eq!(missing, ProviderError::permanent(JobCode::AudioNotFound));
    let directory = scripts
        .engine(GOOD, long)
        .transcribe(scripts.dir.path(), &options())
        .await
        .unwrap_err();
    assert_eq!(directory, ProviderError::permanent(JobCode::AudioNotFound));
    let not_there = WhisperLocal::new(&WhisperSettings {
        command: "/no/such/program".to_owned(),
        models_dir: PathBuf::from("/tmp"),
        timeout: long,
    })
    .unwrap();
    assert_eq!(
        not_there.transcribe(&audio, &options()).await.unwrap_err(),
        ProviderError::retryable(JobCode::SttFailed)
    );

    let pid_file = scripts.dir.path().join("pid");
    let sleeper = format!("echo $$ > {}\nexec sleep 30\n", pid_file.display());
    let started = std::time::Instant::now();
    let timed_out = run(&sleeper, Duration::from_secs(1)).await.unwrap_err();
    assert_eq!(timed_out, ProviderError::retryable(JobCode::SttTimeout));
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_owned();
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "child {pid} is still there"
    );
}

#[tokio::test]
async fn f01_r07_command_adapter_gives_the_child_a_clean_environment_and_one_argument_per_value() {
    let scripts = Scripts::new();
    let strange = scripts.audio("-rf x \"$(id)\".wav");
    let dump = scripts.dir.path().join("environment");
    let args = scripts.dir.path().join("args");
    let script = format!(
        "env > {}\nprintf '%s\\n' \"$@\" > {}\n{GOOD}",
        dump.display(),
        args.display()
    );
    let engine = scripts.engine(&script, Duration::from_secs(20));
    words_for(&engine, &strange, &options()).await.unwrap();
    let environment = std::fs::read_to_string(&dump).unwrap();
    let names: Vec<&str> = environment
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .collect();
    assert!(environment.contains("HF_HUB_OFFLINE=1"));
    for name in &names {
        assert!(
            [
                "PATH",
                "HOME",
                "LANG",
                "HF_HUB_OFFLINE",
                "PWD",
                "SHLVL",
                "_",
                "OLDPWD"
            ]
            .contains(name),
            "the child sees {name}"
        );
    }
    for left_out in [
        "CARGO_MANIFEST_DIR",
        "DATABASE_URL",
        "TEST_DATABASE_URL",
        "NATS_URL",
        "ANTHROPIC_API_KEY",
    ] {
        assert!(!names.contains(&left_out), "{left_out}");
    }
    let given: Vec<String> = std::fs::read_to_string(&args)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(given.len(), 8, "{given:?}");
    assert_eq!(given[0], "--audio");
    assert_eq!(given[1], strange.display().to_string());
    assert_eq!(&given[2..4], ["--model", "medium.en"]);
    assert_eq!(given[4], "--models-dir");
    assert_eq!(&given[6..], ["--language", "en"]);
}

#[tokio::test]
async fn f01_r07_swapping_the_engine_changes_no_caller() {
    let scripts = Scripts::new();
    let audio = scripts.audio("clip.wav");
    let command = scripts.engine(GOOD, Duration::from_secs(20));
    let engines: [&dyn SttEngine; 2] = [&FakeStt, &command];
    for engine in engines {
        let result: Transcript = words_for(engine, &audio, &options()).await.unwrap();
        assert_usable(&result);
    }
}

#[tokio::test]
#[ignore = "needs a real Whisper install: WHISPER_COMMAND, WHISPER_MODELS_DIR, WHISPER_TEST_AUDIO"]
async fn f01_r07_real_whisper_on_a_short_clip() {
    let get = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    // Tests run inside the package folder; a path written from the repository root still works.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let command: Vec<String> = get("WHISPER_COMMAND")
        .split_whitespace()
        .map(|part| match root.join(part).canonicalize() {
            Ok(found) if !Path::new(part).is_absolute() && found.is_file() => {
                found.display().to_string()
            }
            _ => part.to_owned(),
        })
        .collect();
    let engine = WhisperLocal::new(&WhisperSettings {
        command: command.join(" "),
        models_dir: PathBuf::from(get("WHISPER_MODELS_DIR")),
        timeout: Duration::from_secs(900),
    })
    .unwrap();
    let audio = PathBuf::from(get("WHISPER_TEST_AUDIO"));
    let result = words_for(&engine, &audio, &options()).await.unwrap();
    assert!(result.words.len() >= 20, "{} words", result.words.len());
    assert_usable(&result);
    println!("{} words, language {}", result.words.len(), result.language);
}
