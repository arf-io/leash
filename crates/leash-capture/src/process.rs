//! Start the legacy collector with its own stdin options protocol.

use std::io::{self, Write};
use std::process::{Child, Command, Stdio};

use base64::{engine::general_purpose::URL_SAFE, Engine};
use flate2::{write::ZlibEncoder, Compression};
use serde_json::{Map, Value};

use crate::collector::SourceCursor;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not encode collector options")]
    Encode(#[from] serde_json::Error),
    #[error("could not start the collector or send its options")]
    Io(#[from] io::Error),
}

/// The caller supplies the installed collector command and its non-cursor
/// options. Pass the stored positions from the checkpoint for this run.
pub fn start_collector<'a>(
    mut command: Command,
    mut options: Map<String, Value>,
    positions: impl IntoIterator<Item = &'a SourceCursor>,
) -> Result<Child, StartError> {
    let cursors = positions.into_iter().map(|cursor| {
        let mut fields = cursor.details.clone();
        fields.insert("offset".into(), Value::from(cursor.offset));
        (cursor.source.clone(), Value::Object(fields))
    });
    options.insert("cursors".into(), Value::Object(cursors.collect()));
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    serde_json::to_writer(&mut encoder, &options)?;
    let encoded = URL_SAFE.encode(encoder.finish()?);

    let mut child = command
        .arg("--stdin-options")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("collector stdin is missing"))
        .and_then(|mut stdin| stdin.write_all(encoded.as_bytes()));
    if let Err(error) = sent {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    Ok(child)
}

#[cfg(all(test, unix))]
mod tests {
    use flate2::read::ZlibDecoder;
    use serde_json::json;

    use super::*;

    #[test]
    fn passes_the_original_cursor_fields_as_compressed_stdin_options() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "test \"$1\" = --stdin-options && cat", "collector"]);
        let options =
            serde_json::from_value(json!({ "budget": 4096, "harness": "sample" })).unwrap();
        let cursor: SourceCursor = serde_json::from_value(json!({
            "source": "sample.ndjson",
            "inode": "sample-inode",
            "offset": 32,
            "size": 70,
            "state": { "parent": "sample-session" },
        }))
        .unwrap();

        let output = start_collector(command, options, [&cursor])
            .unwrap()
            .wait_with_output()
            .unwrap();
        assert!(output.status.success());
        let compressed = URL_SAFE.decode(output.stdout).unwrap();
        let decoded: Value =
            serde_json::from_reader(ZlibDecoder::new(compressed.as_slice())).unwrap();
        assert_eq!(
            decoded,
            json!({
                "budget": 4096,
                "harness": "sample",
                "cursors": {
                    "sample.ndjson": {
                        "inode": "sample-inode",
                        "offset": 32,
                        "size": 70,
                        "state": { "parent": "sample-session" },
                    },
                },
            })
        );
    }
}
