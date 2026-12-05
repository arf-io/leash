use std::path::Path;

use leash_api::{
    AgentIdentity, AgentOverview, AgentState, AgentSummary, Anchor, ControlGrade, Cost, CostKind,
    GradeCount, HostLabel, QueryResult, Refusal, Row, SessionOverview, SortKey, Window,
};
use leash_model::{AgentId, SessionId, Timestamp};
use leash_store::{AgentRow, Cursor, SessionRow, Snapshot};

use crate::window::take_window;

pub fn read_agent(
    snapshot: &mut Snapshot<'_>,
    agent: &AgentId,
    session: &SessionId,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let identity = snapshot
        .agents(through)
        .map_err(|_| Refusal::Unavailable)?
        .into_iter()
        .find(|row| &row.id == agent)
        .ok_or(Refusal::NotFound)?;
    let session_row = snapshot
        .sessions(through)
        .map_err(|_| Refusal::Unavailable)?
        .into_iter()
        .find(|row| &row.id == session && row.agent.as_ref() == Some(agent))
        .ok_or(Refusal::NotFound)?;
    let records_by_grade = snapshot
        .grades(session, through)
        .map_err(|_| Refusal::Unavailable)?
        .into_iter()
        .map(|(grade, count)| GradeCount { grade, count })
        .collect();
    let spend = match session_row.cost_kind.as_deref() {
        Some("reported") => Some(CostKind::Reported),
        Some("estimated") => Some(CostKind::Estimated),
        _ => None,
    }
    .map(|kind| Cost {
        usd_micros: session_row.cost,
        kind,
    });
    Ok(QueryResult::AgentOverview(Box::new(AgentOverview {
        agent: agent.clone(),
        summary: summary(&identity, &session_row)?,
        effort: None,
        cell: None,
        context: None,
        spend,
        records_by_grade,
    })))
}

pub fn summary(agent: &AgentRow, session: &SessionRow) -> Result<AgentSummary, Refusal> {
    // An imported agent is identified by the workspace it was seen in.
    let name = Path::new(&agent.workspace)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&agent.harness)
        .to_owned();
    Ok(AgentSummary {
        identity: AgentIdentity {
            ordinal: u64::from(agent.ordinal),
            name,
            role: None,
        },
        session: session.id.clone(),
        state: agent_state(&session.state)?,
        control: ControlGrade::Observed,
        harness: session.harness.clone(),
        model: session.model.clone(),
        host: HostLabel {
            id: session.host.clone(),
            name: None,
        },
        tokens: Some(session.tokens),
    })
}

pub fn read_sessions(
    snapshot: &mut Snapshot<'_>,
    agent: &AgentId,
    window: &Window,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let mut rows = snapshot
        .sessions(through)
        .map_err(|_| Refusal::Unavailable)?
        .into_iter()
        .filter(|session| session.agent.as_ref() == Some(agent))
        .map(session_row)
        .collect::<Result<Vec<_>, _>>()?;
    rows.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
    if let Anchor::At { sort_key } = &window.anchor {
        let (time, id) = sort_key.0.split_once('/').ok_or(Refusal::InvalidWindow)?;
        if time.parse::<Timestamp>().is_err() || id.parse::<SessionId>().is_err() {
            return Err(Refusal::InvalidWindow);
        }
    }
    Ok(QueryResult::AgentSessions(take_window(rows, window)))
}

fn session_row(session: SessionRow) -> Result<Row<SessionId, SessionOverview>, Refusal> {
    let state = agent_state(&session.state)?;
    let sort_key = SortKey(format!("{}/{}", session.started, session.id));
    Ok(Row {
        key: session.id,
        sort_key,
        item: SessionOverview {
            started: session.started,
            ended: None,
            turns: u64::from(session.turns),
            state,
            model: session.model,
        },
    })
}

fn agent_state(state: &str) -> Result<AgentState, Refusal> {
    Ok(match state {
        "working" => AgentState::Working,
        "waiting" => AgentState::Waiting,
        "idle" => AgentState::Idle,
        "done" => AgentState::Done,
        "held" => AgentState::Held,
        "listening" => AgentState::Listening,
        _ => return Err(Refusal::Unavailable),
    })
}
