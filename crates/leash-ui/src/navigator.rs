//! Read-only record navigation. Only the active request may replace the visible page.
use leash_api::{
    ClientMessage, FileDiff, LocalClient, Query, QueryResult, RecordSummary, RecordText, RequestId,
    ServerMessage,
};
use leash_model::{Kind, Plane, RecordId, SessionId};
use serde_json::{json, Value};
use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

#[cfg(test)]
mod frames;

const LIMIT: NonZeroU16 = NonZeroU16::new(60).unwrap();

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Lens(String),
    Proof(String),
    File(String),
    Effects(String),
    Files,
    Git,
    Search(String),
    Recent,
    Feed {
        session: Option<SessionId>,
        plane: Plane,
        kind: Option<Kind>,
        summary: bool,
    },
    Text(String),
    Diff(String, String),
}
impl Target {
    fn title(&self) -> &'static str {
        match self {
            Self::Lens(_) => "Lens",
            Self::Proof(_) => "Proof",
            Self::File(_) => "File story",
            Self::Effects(_) => "File effects",
            Self::Files => "Files",
            Self::Git => "Git",
            Self::Search(_) => "Search",
            Self::Recent => "Records",
            Self::Feed { .. } => "Feed",
            Self::Text(_) => "Record text",
            Self::Diff(..) => "Version diff",
        }
    }
}
#[derive(Clone, Default)]
struct Page {
    summary: String,
    rows: Vec<Item>,
    more: bool,
}
#[derive(Clone)]
struct Item {
    label: String,
    target: Option<Target>,
    record: Option<String>,
    kind: Option<Kind>,
}
impl Page {
    fn item(&mut self, label: impl Into<String>, target: Option<Target>, record: Option<String>) {
        self.rows.push(Item {
            label: label.into(),
            target,
            record,
            kind: None,
        });
    }
    fn record(&mut self, r: &RecordSummary, text: &str) {
        let id = r.record.to_string();
        self.item(
            format!("{}   {}   {}   {text}", r.at, r.kind, r.grade),
            Some(Target::Lens(id.clone())),
            Some(id),
        );
    }
    fn feed_row(&mut self, id: String, kind: Kind, at: &str, title: &str, text: Option<&str>) {
        let label = match text.filter(|s| !s.is_empty()) {
            Some(text) => format!("{at}   {kind}   {title}   {text}"),
            None => format!("{at}   {kind}   {title}"),
        };
        self.rows.push(Item {
            label,
            target: Some(Target::Lens(id.clone())),
            record: Some(id),
            kind: Some(kind),
        });
    }
    fn text(&mut self, id: &str, text: &str) {
        self.summary = id.into();
        // The shortest supported screen can show one chunk without horizontal scrolling.
        for line in text.split('\n') {
            let mut chars = line.chars().peekable();
            loop {
                self.item(
                    chars.by_ref().take(64).collect::<String>(),
                    None,
                    Some(id.into()),
                );
                if chars.peek().is_none() {
                    break;
                }
            }
        }
    }
}
fn target(id: &str) -> Option<Target> {
    match id.split_once('_')?.0 {
        "rc" => Some(Target::Lens(id.into())),
        "fi" => Some(Target::File(id.into())),
        "tc" => Some(Target::Effects(id.into())),
        _ => None,
    }
}
struct Reader(LocalClient);
impl Reader {
    fn reply(&mut self, query: Query) -> Result<ServerMessage, String> {
        self.0
            .send(&ClientMessage::Query {
                request_id: RequestId(1),
                query,
            })
            .map_err(|e| e.to_string())?;
        self.0
            .receive()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "The daemon closed the query.".into())
    }
    fn get(&mut self, query: Query) -> Result<QueryResult, String> {
        match self.reply(query)? {
            ServerMessage::QueryResult { result, .. } => Ok(result),
            ServerMessage::Refused { error, .. } => Err(format!("The daemon returned {error:?}.")),
            _ => Err("Unexpected query reply.".into()),
        }
    }
    fn search(&mut self, term: &str, page: &mut Page) -> Result<(), String> {
        page.summary = term.to_owned();
        if term.is_empty() {
            return Ok(());
        }
        let QueryResult::SearchText(lexical) = self.get(Query::SearchText {
            term: term.into(),
            limit: LIMIT,
        })?
        else {
            return Err("Unexpected text search reply.".into());
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut add = |label, hits: leash_api::GraphPage<RecordSummary>| {
            page.more |= hits.truncated;
            for hit in hits.items {
                if seen.insert(hit.record.clone()) {
                    let preview = hit
                        .preview
                        .as_ref()
                        .map_or(hit.record.as_str(), |p| p.text.as_str());
                    page.item(
                        format!("{label} · {}   {preview}", hit.kind),
                        Some(Target::Lens(hit.record.to_string())),
                        Some(hit.record.to_string()),
                    );
                }
            }
        };
        add("Text", lexical);
        let status = match self.reply(Query::SearchMeaning {
            term: term.into(),
            limit: LIMIT,
        }) {
            Ok(ServerMessage::QueryResult {
                result: QueryResult::SearchVector(rows),
                ..
            }) => {
                add("Meaning", rows);
                "Text and meaning"
            }
            Ok(ServerMessage::Refused {
                error:
                    leash_api::Refusal::NotRecordedYet {
                        surface: leash_api::Surface::MeaningSearch,
                    },
                ..
            }) => "Text · no meaning model configured",
            Ok(ServerMessage::Refused {
                error: leash_api::Refusal::InvalidSearch,
                ..
            }) => "Text · terms outside the model vocabulary",
            _ => "Text · meaning search unavailable",
        };
        page.summary = format!("{term}\n{status}");
        Ok(())
    }
    fn inspect(&mut self, id: &RecordId, proof: bool, page: &mut Page) -> Result<(), String> {
        if let QueryResult::Proof(p) = self.get(Query::Proof { record: id.clone() })? {
            page.summary = format!(
                "{}  ·  {}  ·  {}\n{} · {} source",
                p.record.kind, p.record.grade, p.record.at, id, p.source
            );
            if p.record.grade == leash_model::Grade::Failed {
                page.summary.push_str("\nCustody verification failed.");
                return Ok(());
            }
            if proof {
                if let Some(n) = p.bytes {
                    page.item(format!("{n} captured bytes"), None, None);
                }
                if let Some(hash) = p.digest {
                    page.item(format!("Verified digest   {hash}"), None, None);
                }
                if let Some(seq) = p.sequence {
                    page.item(format!("Reported ledger sequence   {seq}"), None, None);
                }
            } else if let Ok(QueryResult::RecordDetail(detail)) =
                self.get(Query::RecordDetail { record: id.clone() })
            {
                let text = match detail.text {
                    RecordText::Available { text } => text,
                    RecordText::Withheld { bytes } => format!("{bytes} bytes withheld"),
                };
                page.summary.push_str(&format!("\n{}", brief(&text, 240)));
            }
        }
        let mut calls = Vec::new();
        if let QueryResult::Linked(links) = self.get(Query::Linked { record: id.clone() })? {
            for link in links.outgoing {
                let name = link.to.as_str();
                if link.kind == leash_model::RefKind::About {
                    if let Ok(call) = name.parse::<leash_model::ToolCallId>() {
                        calls.push(call);
                    }
                }
                page.item(
                    format!("→ {}  {name}", link.kind),
                    target(name),
                    name.starts_with("rc_").then(|| name.to_owned()),
                );
            }
            page.more |= links.incoming.truncated;
            for link in links.incoming.items {
                page.record(&link.from, &format!("← {}", link.kind));
            }
        }
        if !proof {
            for call in calls {
                self.effects(call, page)?;
            }
        }
        Ok(())
    }
    fn effects(&mut self, call: leash_model::ToolCallId, page: &mut Page) -> Result<(), String> {
        if let QueryResult::FileEffects(effects) = self.get(Query::FileEffects { call })? {
            page.more |= effects.truncated;
            let mut stories = std::collections::BTreeSet::new();
            for effect in effects.items {
                let source = effect.source.as_deref().unwrap_or("observation");
                let path = effect.path.as_deref().unwrap_or("path withheld");
                let operation = effect.operation.as_deref().unwrap_or("effect");
                if let Some(file) = effect.file.filter(|id| stories.insert(id.clone())) {
                    page.item(
                        format!("File story · {path}"),
                        Some(Target::File(file.to_string())),
                        Some(effect.observation.record.to_string()),
                    );
                }
                page.record(
                    &effect.observation,
                    &format!("{operation}  {path} · {source}"),
                );
            }
        }
        Ok(())
    }
    fn load(&mut self, t: &Target) -> Result<Page, String> {
        let mut p = Page::default();
        let bad = |_| "The stored identifier is invalid.".to_string();
        match t {
            Target::Text(id) => {
                let QueryResult::RecordDetail(detail) = self.get(Query::RecordDetail {
                    record: id.parse().map_err(bad)?,
                })?
                else {
                    return Err("Unexpected record detail reply".into());
                };
                match detail.text {
                    RecordText::Available { text } => p.text(id, &text),
                    RecordText::Withheld { bytes } => p.summary = format!("{bytes} bytes withheld"),
                }
            }
            Target::Feed {
                session,
                plane,
                kind,
                summary,
            } => {
                let session = session
                    .clone()
                    .ok_or("Select an agent session to read its feed.")?;
                let feed = match kind {
                    Some(kind) => leash_api::Feed::Filtered {
                        plane: *plane,
                        kind: *kind,
                    },
                    None => leash_api::Feed::Plane { plane: *plane },
                };
                let result = self.get(Query::Feed {
                    session,
                    feed,
                    window: leash_api::Window {
                        anchor: leash_api::Anchor::End,
                        before: LIMIT.get(),
                        after: 0,
                    },
                })?;
                let QueryResult::Feed(feed) = result else {
                    return Err("Unexpected feed reply".into());
                };
                p.more = feed.position.total > feed.rows.len() as u64;
                for row in feed.rows.into_iter().rev() {
                    let entry = row.item;
                    p.feed_row(
                        row.key.to_string(),
                        entry.kind,
                        &entry.at.to_string(),
                        entry.title.as_ref().map_or("", |t| t.text.as_str()),
                        summary.then_some(entry.summary.text.as_str()),
                    );
                }
            }
            Target::Lens(r) | Target::Proof(r) => self.inspect(
                &r.parse().map_err(bad)?,
                matches!(t, Target::Proof(_)),
                &mut p,
            )?,
            Target::Effects(call) => {
                p.summary = call.clone();
                self.effects(call.parse().map_err(bad)?, &mut p)?;
            }
            Target::Files | Target::Git | Target::Recent => {
                let query = match t {
                    Target::Files => Query::Files { limit: LIMIT },
                    Target::Git => Query::Browse {
                        kind: Some(Kind::Git),
                        limit: LIMIT,
                    },
                    _ => Query::Browse {
                        kind: None,
                        limit: LIMIT,
                    },
                };
                if let QueryResult::Browse(rows) = self.get(query)? {
                    p.more = rows.truncated;
                    for entry in rows.items {
                        let label = entry.label.as_ref().map_or("", |v| v.text.as_str());
                        if matches!(t, Target::Files) {
                            if let Some(file) = entry.file {
                                p.item(
                                    format!(
                                        "{}   {}",
                                        entry.record.at,
                                        if label.is_empty() {
                                            file.as_str()
                                        } else {
                                            label
                                        }
                                    ),
                                    Some(Target::File(file.to_string())),
                                    Some(entry.record.record.to_string()),
                                );
                            }
                        } else {
                            p.record(&entry.record, label);
                        }
                    }
                }
            }
            Target::Search(term) => self.search(term, &mut p)?,
            Target::File(id) => {
                if let QueryResult::FileStory(story) = self.get(Query::FileStory {
                    file: id.parse().map_err(bad)?,
                    limit: LIMIT,
                })? {
                    p.more = story.truncated;
                    p.summary = story
                        .items
                        .iter()
                        .find_map(|v| v.path.clone())
                        .unwrap_or_else(|| id.clone());
                    let held: Vec<_> = story.items.iter().filter(|v| v.bytes.is_some()).collect();
                    for (n, v) in story.items.iter().enumerate() {
                        let who = match (&v.session, &v.harness) {
                            (Some(id), Some(harness)) => format!("{harness} · {id}"),
                            (Some(id), None) => id.to_string(),
                            _ => "writer unknown".into(),
                        };
                        let label = format!(
                            "{}  {}   {who}   {}",
                            v.observation.at,
                            v.observation.grade,
                            v.bytes
                                .as_ref()
                                .map_or("observation".into(), |b| format!("{} bytes", b.length))
                        );
                        let record = v.observation.record.to_string();
                        p.item(
                            label,
                            Some(Target::Lens(record.clone())),
                            Some(record.clone()),
                        );
                        if let Some(call) = &v.call {
                            p.item(
                                "   Files changed by this tool call",
                                Some(Target::Effects(call.to_string())),
                                Some(record.clone()),
                            );
                        }
                        if let Some(session) = &v.session {
                            p.item(
                                format!(
                                    "   Open writer session · {}",
                                    v.harness.as_deref().unwrap_or("unknown harness")
                                ),
                                Some(Target::Feed {
                                    session: Some(session.clone()),
                                    plane: Plane::Hands,
                                    kind: None,
                                    summary: true,
                                }),
                                None,
                            );
                        }
                        if v.bytes.is_some() {
                            if let Some(old) =
                                held.iter().find(|x| x.observation.at < v.observation.at)
                            {
                                p.item(
                                    "   Before → this",
                                    Some(Target::Diff(
                                        old.observation.record.to_string(),
                                        record.clone(),
                                    )),
                                    Some(record.clone()),
                                );
                            }
                            if let Some(new) =
                                story.items[..n].iter().rev().find(|x| x.bytes.is_some())
                            {
                                p.item(
                                    "   This → next",
                                    Some(Target::Diff(
                                        record.clone(),
                                        new.observation.record.to_string(),
                                    )),
                                    Some(record),
                                );
                            }
                        }
                    }
                }
            }
            Target::Diff(old, new) => {
                let QueryResult::FileDiff(result) = self.get(Query::FileDiff {
                    before: old.parse().map_err(bad)?,
                    after: new.parse().map_err(bad)?,
                })?
                else {
                    return Err("Unexpected diff reply".into());
                };
                match result {
                    FileDiff::Identical => p.summary = "Identical file bytes.".into(),
                    FileDiff::Binary {
                        before_bytes,
                        after_bytes,
                    } => {
                        p.summary =
                            format!("Binary files differ · {before_bytes} → {after_bytes} bytes")
                    }
                    FileDiff::TooLarge {
                        before_bytes,
                        after_bytes,
                    } => {
                        p.summary = format!(
                            "Too large for the display · {before_bytes} → {after_bytes} bytes"
                        )
                    }
                    FileDiff::Text { lines, omitted } => {
                        p.summary = format!("{} changed lines", lines.len() + omitted);
                        p.more = omitted > 0;
                        for l in lines {
                            let (sym, n) = l
                                .before
                                .map_or(('+', l.after.unwrap_or_default()), |n| ('-', n));
                            p.item(
                                format!(
                                    "{sym}{n:>5}   {}{}{}",
                                    l.text,
                                    if l.clipped { "…" } else { "" },
                                    if l.newline {
                                        ""
                                    } else {
                                        "   [no final newline]"
                                    }
                                ),
                                None,
                                None,
                            );
                        }
                    }
                }
            }
        }
        Ok(p)
    }
}
fn brief(s: &str, limit: usize) -> String {
    let mut chars = s.chars();
    let mut text: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() && limit > 0 {
        text.pop();
        text.push('…');
    }
    text
}
fn live(socket: &Path, target: &Target) -> Result<Page, String> {
    let client = LocalClient::connect(socket).map_err(|e| e.to_string())?;
    client
        .stream()
        .set_read_timeout(Some(Duration::from_secs(4)))
        .map_err(|e| e.to_string())?;
    Reader(client).load(target)
}

#[derive(Clone)]
struct Position {
    target: Target,
    selected: usize,
    anchor: Option<Target>,
}
pub(crate) struct Navigator {
    send: mpsc::Sender<(u64, Target)>,
    recv: mpsc::Receiver<(u64, Result<Page, String>)>,
    trail: Vec<Position>,
    page: Page,
    request: u64,
    dirty: bool,
    loading: bool,
    pub(crate) editing: bool,
    term: String,
    size: (u16, u16),
}
impl Navigator {
    pub(crate) fn new(socket: Option<PathBuf>, sample: Option<&'static str>) -> Self {
        let (send, worker) = mpsc::channel::<(u64, Target)>();
        let (reply, recv) = mpsc::channel();
        thread::spawn(move || {
            let sample = sample.and_then(|s| serde_json::from_str::<Value>(s).ok());
            while let Ok(mut work) = worker.recv() {
                for latest in worker.try_iter() {
                    work = latest;
                }
                let result = match &socket {
                    Some(s) => live(s, &work.1),
                    None => Ok(sample_page(sample.as_ref(), &work.1)),
                };
                if reply.send((work.0, result)).is_err() {
                    break;
                }
            }
        });
        Self {
            send,
            recv,
            trail: Vec::new(),
            page: Page::default(),
            request: 0,
            dirty: true,
            loading: false,
            editing: false,
            term: String::new(),
            size: (0, 0),
        }
    }
    fn remember(&mut self) {
        if !self.loading {
            if let Some(pos) = self.trail.last_mut() {
                pos.anchor = self
                    .page
                    .rows
                    .get(pos.selected)
                    .and_then(|i| i.target.clone());
            }
        }
    }
    pub(crate) fn open(&mut self, t: Target) {
        self.remember();
        self.trail.push(Position {
            target: t,
            selected: 0,
            anchor: None,
        });
        self.fetch();
    }
    fn fetch(&mut self) {
        if let Some(pos) = self.trail.last() {
            self.request += 1;
            self.loading = true;
            self.dirty = true;
            self.page = Page::default();
            let _ = self.send.send((self.request, pos.target.clone()));
        }
    }
    pub(crate) fn start(&mut self, t: Target) {
        self.trail.clear();
        self.editing = false;
        self.open(t);
    }
    pub(crate) fn search(&mut self) {
        self.term.clear();
        self.editing = true;
        self.dirty = true;
    }
    /// False returns control to the originating screen.
    pub(crate) fn key(&mut self, k: u32) -> bool {
        use nocturne::raw;
        if self.editing {
            if k == raw::NT_KEY_ENTER || k == 13 {
                self.editing = false;
                let term = self.term.trim().to_owned();
                if let Some(pos) = self
                    .trail
                    .last_mut()
                    .filter(|p| p.target == Target::Search(String::new()))
                {
                    pos.target = Target::Search(term);
                    self.fetch();
                } else {
                    self.open(Target::Search(term));
                }
            } else if k == raw::NT_KEY_ESCAPE {
                self.editing = false;
            } else if k == raw::NT_KEY_BACKSPACE || k == 127 {
                self.term.pop();
            } else if let Some(c) = char::from_u32(k).filter(|c| !c.is_control()) {
                if self.term.len() < 256 {
                    self.term.push(c);
                }
            }
            self.dirty = true;
            return true;
        }
        if k == raw::NT_KEY_ESCAPE || k == u32::from(b'b') {
            self.trail.pop();
            if self.trail.is_empty() {
                return false;
            }
            self.fetch();
            return true;
        }
        let Some(pos) = self.trail.last_mut() else {
            return false;
        };
        let item = self.page.rows.get(pos.selected);
        match k {
            k if k == raw::NT_KEY_ENTER || k == u32::from(b'p') || k == 32 => {
                if let Some(next) = item.and_then(|r| r.target.clone()) {
                    self.open(next);
                }
            }
            k if k == u32::from(b'j') => {
                pos.selected = pos
                    .selected
                    .saturating_add(1)
                    .min(self.page.rows.len().saturating_sub(1))
            }
            k if k == u32::from(b'k') => pos.selected = pos.selected.saturating_sub(1),
            k if k == u32::from(b'6') => {
                let id = match &pos.target {
                    Target::Lens(id) | Target::Proof(id) => Some(id.clone()),
                    _ => item.and_then(|r| r.record.clone()),
                };
                if let Some(id) = id {
                    self.open(Target::Proof(id));
                }
            }
            k if k == u32::from(b'x') => {
                let id = match &pos.target {
                    Target::Lens(id) | Target::Proof(id) => Some(id.clone()),
                    _ => item.and_then(|r| r.record.clone()),
                };
                if let Some(id) = id {
                    self.open(Target::Text(id));
                }
            }
            k if k == u32::from(b'f') || k == u32::from(b'd') => {
                if let Target::Feed { kind, summary, .. } = &mut pos.target {
                    if k == u32::from(b'd') {
                        *summary = !*summary;
                    } else if kind.is_some() {
                        *kind = None;
                    } else {
                        *kind = item.and_then(|r| r.kind);
                    }
                    self.remember();
                    self.fetch();
                }
            }
            k if k == u32::from(b'r') => {
                self.remember();
                self.fetch()
            }
            k if k == u32::from(b'/') => self.search(),
            _ => {}
        }
        self.dirty = true;
        true
    }
    pub(crate) fn commands(&mut self, size: (u16, u16), sample: bool) -> Option<Value> {
        while let Ok((id, result)) = self.recv.try_recv() {
            if id == self.request {
                self.page = result.unwrap_or_else(|summary| Page {
                    summary,
                    ..Default::default()
                });
                if let Some(pos) = self.trail.last_mut() {
                    if let Some(index) = pos.anchor.as_ref().and_then(|a| {
                        self.page
                            .rows
                            .iter()
                            .position(|r| r.target.as_ref() == Some(a))
                    }) {
                        pos.selected = index;
                    }
                }
                self.loading = false;
                self.dirty = true;
            }
        }
        if !self.dirty && self.size == size {
            return None;
        }
        self.dirty = false;
        self.size = size;
        let trail = self
            .trail
            .iter()
            .map(|p| p.target.title())
            .collect::<Vec<_>>()
            .join("  ›  ");
        let pos = self.trail.last_mut()?;
        if !self.loading {
            pos.selected = pos.selected.min(self.page.rows.len().saturating_sub(1));
        }
        let selected = pos.selected;
        let height = usize::from(size.1.saturating_sub(10)).max(1);
        let start = selected
            .saturating_sub(height / 2)
            .min(self.page.rows.len().saturating_sub(height));
        let width = usize::from(size.0.saturating_sub(7));
        let rows = self
            .page
            .rows
            .iter()
            .enumerate()
            .skip(start)
            .take(height)
            .map(|(i, row)| {
                format!(
                    "{} {}",
                    if i == selected { "▸" } else { " " },
                    brief(&row.label, width)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let title = pos.target.title();
        let summary = if self.editing {
            format!("Find  {}▏", self.term)
        } else if let Target::Feed {
            plane,
            kind,
            summary,
            ..
        } = &pos.target
        {
            if self.page.summary.is_empty() {
                format!(
                    "{plane}  ·  {}  ·  {}",
                    kind.map_or("all kinds", |k| k.name()),
                    if *summary { "summary" } else { "one line" }
                )
            } else {
                self.page.summary.clone()
            }
        } else {
            self.page
                .summary
                .lines()
                .take(3)
                .map(|l| brief(l, width))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let status = if self.loading {
            "Reading…".into()
        } else if self.page.rows.is_empty() && matches!(pos.target, Target::Proof(_)) {
            "No further evidence recorded.".into()
        } else if self.page.rows.is_empty() {
            "No rows in this view.".into()
        } else {
            format!(
                "{} of {}{}",
                selected + 1,
                self.page.rows.len(),
                if self.page.more {
                    " · more available"
                } else {
                    ""
                }
            )
        };
        let fields = [
            (
                "trail",
                format!("{}   /   {trail}", if sample { "sample" } else { "live" }),
            ),
            ("title", title.to_owned()),
            ("summary", summary),
            ("rows", rows),
            ("selection", status),
            (
                "keys",
                if self.editing {
                    "Enter  search     Esc  cancel"
                } else if matches!(pos.target, Target::Feed { .. }) {
                    "j/k select  Enter lens  f kind  d depth  x text  / search  b back  r refresh"
                } else if matches!(pos.target, Target::Lens(_)) {
                    "j/k select  Enter pivot  x text  6 proof  / search  b back  r refresh"
                } else {
                    "j/k  select    Enter  pivot    6  proof    /  search    b  back    r  refresh"
                }
                .into(),
            ),
        ];
        Some(Value::Array(
            fields
                .into_iter()
                .map(|(id, text)| json!({"op":"label","id":format!("graph-{id}"),"text":text}))
                .collect(),
        ))
    }
}
fn sample_page(sample: Option<&Value>, t: &Target) -> Page {
    let mut p = Page::default();
    let Some(data) = sample else { return p };
    let mut files = std::collections::BTreeSet::new();
    let mut selected_call = None;
    for feed in ["mind", "hands", "world"] {
        for row in data["queries"][feed]["rows"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let id = row["key"].as_str().unwrap_or_default();
            let r = &row["row"];
            let path = r["target"]["text"].as_str();
            let file = path.filter(|_| r["kind"] == "fs.observation");
            let label = format!(
                "{}   reported {}   {}",
                r["kind"].as_str().unwrap_or("record"),
                r["grade"].as_str().unwrap_or(""),
                r["summary"]["text"].as_str().unwrap_or("")
            );
            match t {
                Target::Text(key) if key == id => {
                    p.text(id, r["summary"]["text"].as_str().unwrap_or(""))
                }
                Target::Feed {
                    plane,
                    kind,
                    summary,
                    ..
                } if plane.name() == feed => {
                    if let Some(row_kind) = r["kind"].as_str().and_then(|s| s.parse().ok()) {
                        if kind.is_none() || *kind == Some(row_kind) {
                            p.feed_row(
                                id.into(),
                                row_kind,
                                r["at"].as_str().unwrap_or(""),
                                r["title"]["text"].as_str().unwrap_or(""),
                                r["summary"]["text"].as_str().filter(|_| *summary),
                            );
                        }
                    }
                }
                Target::Lens(key) | Target::Proof(key) if key == id => {
                    p.summary = format!("{label}\n{id}");
                    if matches!(t, Target::Lens(_)) {
                        if let Some(path) = file {
                            p.item(path, Some(Target::File(path.into())), Some(id.into()));
                        }
                        if let Some(call) = r["call"].as_str() {
                            selected_call = Some(call);
                        }
                    }
                }
                Target::Files => {
                    if let Some(path) = file.filter(|p| files.insert(*p)) {
                        p.item(path, Some(Target::File(path.into())), Some(id.into()));
                    }
                }
                Target::File(name) if file == Some(name.as_str()) => {
                    p.summary = name.clone();
                    p.item(label, Some(Target::Lens(id.into())), Some(id.into()));
                }
                Target::Effects(call) if file.is_some() && r["call"] == *call => {
                    let path = file.unwrap_or_default();
                    p.item(path, Some(Target::File(path.into())), Some(id.into()));
                }
                Target::Recent => p.item(label, Some(Target::Lens(id.into())), Some(id.into())),
                Target::Search(q)
                    if !q.is_empty() && label.to_lowercase().contains(&q.to_lowercase()) =>
                {
                    p.item(label, Some(Target::Lens(id.into())), Some(id.into()))
                }
                Target::Git if r["kind"] == "git" => {
                    p.item(label, Some(Target::Lens(id.into())), Some(id.into()))
                }
                _ => {}
            }
        }
    }
    if let Some(call) = selected_call {
        let effects = sample_page(Some(data), &Target::Effects(call.into()));
        p.item(
            format!("File effects · {} observations", effects.rows.len()),
            Some(Target::Effects(call.into())),
            None,
        );
        p.rows.extend(effects.rows);
    }
    if matches!(t, Target::Feed { .. } | Target::File(_)) {
        p.rows.reverse();
    }
    p
}
