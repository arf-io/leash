//! `leash`: the front end on the operator's terminal (m0-33).
//!
//! M0 opens the Pack and Agent screens, read only. With no arguments it looks for a
//! running `leashd`; `--sample` draws the sample world the golden frames use instead.
//! Everything else Leash will do is not available yet, and says so.

use std::path::PathBuf;
use std::process::ExitCode;

use leash_model::PackId;
use leash_ui::terminal::{run, ScreenFiles, Source};

const PACK_SCENE: &str = include_str!("../../../screens/pack/pack.scene.json");
const PACK_PACK: &str = include_str!("../../../screens/pack/pack.pack.json");
const PACK_MAP: &str = include_str!("../../../screens/pack/pack.bind.toml");
const AGENT_SCENE: &str = include_str!("../../../screens/agent/agent.scene.json");
const AGENT_PACK: &str = include_str!("../../../screens/agent/agent.pack.json");
const AGENT_MAP: &str = include_str!("../../../screens/agent/agent.bind.toml");
const PACK_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");
const AGENT_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/agent.json");

const USAGE: &str = "usage: leash [--sample | --socket PATH] [--pack pk_ID]

  leash                 the Pack and Agent screens from a running leashd.
                        The socket is --socket, or LEASH_SOCKET, or live.sock in
                        LEASH_RUNTIME_DIR (where leashd puts it). The pack is
                        --pack or LEASH_PACK, and defaults to the history pack -
                        the one pack there is until packs are declared.
  leash --sample        the same screens from the embedded sample world
  keys: 1 pack · 2 agent · ctrl-q quit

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
    ]
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut sample = false;
    let mut socket: Option<PathBuf> = None;
    let mut pack: Option<String> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--sample" => sample = true,
            "--socket" => socket = args.next().map(PathBuf::from),
            "--pack" => pack = args.next(),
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

    let source = if sample {
        Source::Sample {
            pack_json: PACK_SAMPLE,
            agent_json: AGENT_SAMPLE,
        }
    } else {
        // The socket follows the daemon's own convention: live.sock in its runtime
        // directory. Without any of the three ways to name one, the refusal says all
        // three rather than guessing a path that is nobody's.
        let socket = socket
            .or_else(|| std::env::var_os("LEASH_SOCKET").map(PathBuf::from))
            .or_else(|| {
                std::env::var_os("LEASH_RUNTIME_DIR")
                    .map(|dir| PathBuf::from(dir).join("live.sock"))
            });
        let Some(socket) = socket else {
            eprintln!(
                "leash: no daemon socket named. Give --socket PATH, or LEASH_SOCKET, or \
                 set LEASH_RUNTIME_DIR as leashd does; or run --sample to see the sample \
                 world.\n{USAGE}"
            );
            return ExitCode::FAILURE;
        };
        // Until packs are declared there is one pack, and it needs no naming.
        let pack = match pack
            .or_else(|| std::env::var("LEASH_PACK").ok())
            .map(|id| id.parse::<PackId>())
        {
            Some(Ok(pack)) => pack,
            Some(Err(error)) => {
                eprintln!("leash: the pack id does not parse: {error}");
                return ExitCode::FAILURE;
            }
            None => PackId::history(),
        };
        Source::Live { socket, pack }
    };

    match run(screens(), source) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("leash: {error}");
            ExitCode::FAILURE
        }
    }
}
