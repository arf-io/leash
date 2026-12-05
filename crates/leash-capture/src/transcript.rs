//! Native capture sources accepted by the one-shot importer and daemon.
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use leash_model::{HostId, Timestamp};
use leash_store::{Archive, Store};
use serde::Deserialize;

use crate::native::{self, Format, ImportError, ImportReport};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Codex,
    Claude,
    Hermes,
    Fx,
    Cline,
    Opencode,
    Gemini,
    Aider,
    Agy,
}

impl std::str::FromStr for Harness {
    type Err = serde::de::value::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Harness::deserialize(serde::de::value::StrDeserializer::new(value))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transcript {
    pub harness: Harness,
    pub path: PathBuf,
}

impl Transcript {
    pub fn import<const FOLLOW: bool>(
        &self,
        host: &HostId,
        seen: Timestamp,
        archive: &Archive,
        store: &mut Store,
    ) -> Result<ImportReport, ImportError> {
        let path: &Path = &self.path;
        let read = match self.harness {
            Harness::Claude | Harness::Codex => {
                let format = if self.harness == Harness::Codex {
                    Format::Codex
                } else {
                    Format::ClaudeCode
                };
                let name = path
                    .to_str()
                    .ok_or(ImportError::Format("invalid UTF-8 source path"))?;
                return native::import_lines::<FOLLOW>(
                    BufReader::new(File::open(path)?),
                    format,
                    name,
                    host,
                    seen,
                    archive,
                    store,
                );
            }
            Harness::Hermes => crate::hermes::import_messages,
            Harness::Cline => crate::cline::import,
            Harness::Opencode => crate::opencode::import,
            Harness::Agy => crate::agy::import,
            Harness::Fx => crate::fx::import_root::<FOLLOW>,
            Harness::Gemini => crate::gemini::import,
            Harness::Aider => crate::aider::import,
        };
        read(path, host, seen, archive, store)
    }
}
