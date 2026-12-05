//! `leash`: the front end on the operator's terminal (m0-33).
//!
//! M0 opens the Pack and Agent screens, read only. With no arguments it looks for a
//! running `leashd`; `--sample` draws the sample world the golden frames use instead.
//! Everything else Leash will do is not available yet, and says so.

use std::path::PathBuf;
use std::process::ExitCode;

use leash_api::{runtime_dir, LIVE_SOCKET_NAME};
use leash_model::PackId;
use leash_ui::terminal::{run, SampleFiles, ScreenFiles, Source};

mod graph;
mod transcript;

const PACK_SCENE: &str = include_str!("../../../screens/pack/pack.scene.json");
const PACK_PACK: &str = include_str!("../../../screens/pack/pack.pack.json");
const PACK_MAP: &str = include_str!("../../../screens/pack/pack.bind.toml");
const AGENT_SCENE: &str = include_str!("../../../screens/agent/agent.scene.json");
const AGENT_PACK: &str = include_str!("../../../screens/agent/agent.pack.json");
const AGENT_MAP: &str = include_str!("../../../screens/agent/agent.bind.toml");
const PACK_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");
const AGENT_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/agent.json");

const USAGE: &str = "usage: leash [--sample | --socket PATH] [--pack pk_ID]

  leash                 finds the local daemon, or opens the labeled sample world.
  leash --socket PATH   connects to a particular daemon socket.
  leash --sample        the same screens from the embedded sample world
  leash index-vectors MODEL.vec   index eligible records with a local word2vec model
  leash search --vector MODEL.vec WORDS   rank by cosine similarity
  leash search TEXT     search the recorded history
  leash links RECORD    show incoming and outgoing record links
  leash effects TOOL_CALL_ID   show the files linked to a tool call and the evidence
  leash file FILE_ID    show the observed versions of a file
  leash diff BEFORE AFTER   compare two held versions of the same file
  leash export RECORD DESTINATION   copy a held file version to a new file
  leash restore RECORD DESTINATION  replace a file after holding its current bytes
  leash import-audit FILE   import normalized OS audit events
  leash import-git WORKTREE [REVISION]   compare a commit with watched file versions
  leash import-backups TRANSCRIPT FILE_HISTORY_ROOT   hold Claude pre-edit backups
  leash import-vault ROOT   import historical file versions and their held bytes
  leash import-archive ROOT MANIFEST_SHA256   join a previous custody archive by hash
  leash import-transcript {codex|claude|hermes|fx|cline|opencode|gemini|aider|agy} SOURCE   keep a native transcript
  keys: 1 pack · 2 agent · 3 files · 4 git · 0 strata · / search · space lens · 6 proof · q quit

Every other command is not available yet, and this says so rather than guessing.";

fn screens() -> Vec<ScreenFiles> {
    vec![
        ScreenFiles {
            place: "pack",
            scene: PACK_SCENE,
            pack: Some(PACK_PACK),
            map: PACK_MAP,
        },
        ScreenFiles {
            place: "agent",
            scene: AGENT_SCENE,
            pack: Some(AGENT_PACK),
            map: AGENT_MAP,
        },
        ScreenFiles {
            place: "graph",
            scene: include_str!("../../../screens/graph/graph.scene.json"),
            pack: None,
            map: include_str!("../../../screens/graph/graph.bind.toml"),
        },
        ScreenFiles {
            place: "strata",
            scene: include_str!("../../../screens/strata/strata.scene.json"),
            pack: None,
            map: include_str!("../../../screens/strata/strata.bind.toml"),
        },
    ]
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    let importer = match args.peek().map(String::as_str) {
        Some("import-archive") => Some(transcript::archive as fn(_) -> _),
        Some("import-audit") => Some(transcript::audit as fn(_) -> _),
        Some("import-git") => Some(transcript::git as fn(_) -> _),
        Some("import-backups") => Some(transcript::backups as fn(_) -> _),
        Some("import-vault") => Some(transcript::vault as fn(_) -> _),
        Some("import-transcript") => Some(transcript::run as fn(_) -> _),
        _ => None,
    };
    if let Some(import) = importer {
        args.next();
        return match import(args.collect::<Vec<String>>()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("leash: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if args.peek().is_some_and(|arg| graph::is_command(arg)) {
        return match graph::run(args.collect()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("leash: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let mut sample = false;
    let mut socket: Option<PathBuf> = None;
    let mut pack: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sample" => sample = true,
            "--socket" => {
                let Some(path) = args.next() else {
                    eprintln!("leash: --socket requires a path");
                    return ExitCode::FAILURE;
                };
                socket = Some(PathBuf::from(path));
            }
            "--pack" => {
                let Some(id) = args.next() else {
                    eprintln!("leash: --pack requires a pack ID");
                    return ExitCode::FAILURE;
                };
                pack = Some(id);
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("leash: `{other}` is not available yet\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }

    let sample_files = SampleFiles {
        pack_json: PACK_SAMPLE,
        agent_json: AGENT_SAMPLE,
    };
    let source = if sample {
        Source::Sample(sample_files)
    } else {
        let socket = socket.or_else(|| {
            std::env::var_os("LEASH_SOCKET")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        });
        let pack = pack.or_else(|| std::env::var("LEASH_PACK").ok());
        let auto_socket = socket.is_none();
        let fallback = (auto_socket && pack.is_none()).then_some(sample_files);
        let pack = match pack.map(|id| id.parse::<PackId>()) {
            Some(Ok(pack)) => pack,
            Some(Err(error)) => {
                eprintln!("leash: the pack id does not parse: {error}");
                return ExitCode::FAILURE;
            }
            None => PackId::history(),
        };
        Source::Live {
            socket: socket.unwrap_or_else(|| runtime_dir().join(LIVE_SOCKET_NAME)),
            pack,
            auto_socket,
            fallback,
        }
    };

    match run(screens(), source) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("leash: {error}");
            ExitCode::FAILURE
        }
    }
}
