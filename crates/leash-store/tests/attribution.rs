#[allow(dead_code)]
mod support;

use leash_model::{
    AttributionBasis as Basis, Draft, Grade, HostId, Kind, Plane, Producer, Ref, RefKind,
    SessionId, Subject, Surface, Timestamp, ToolCallId,
};
use leash_store::Store;
use serde_json::json;

#[test]
fn owner_uses_observed_ancestry_and_closed_windows_without_guessing_between_writers() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let at = |seconds: i64| Timestamp::from_unix_micros(seconds * 1_000_000).unwrap();
    let host = HostId::assign(at(1), [8; 10]).unwrap();
    let session = SessionId::of("sample", "first", &host);
    let call = ToolCallId::of(&session, "one");
    let concurrent = ToolCallId::of(&session, "two");
    let draft = |t| Draft {
        kind: Kind::FsObservation,
        plane: Plane::World,
        at: at(t),
        seen: at(t),
        host: host.clone(),
        producer: Producer {
            surface: Surface::Audit,
            key: None,
        },
        subject: Subject {
            session: Some(session.clone()),
            ..Subject::default()
        },
        refs: vec![],
        body: json!({"op":"write","path":"/tree/unnamed","pid":42,"agent_pid":7}),
        grade: Grade::Observed,
        raw: None,
        source: None,
        receipt: None,
    };
    let event = |id: &ToolCallId, t, ended| {
        Draft {
            kind: if ended {
                Kind::ToolResult
            } else {
                Kind::ToolCall
            },
            plane: Plane::Hands,
            producer: Producer {
                surface: Surface::Transcript,
                key: None,
            },
            refs: vec![Ref {
                kind: if ended {
                    RefKind::EffectOf
                } else {
                    RefKind::About
                },
                to: id.clone().into(),
            }],
            body: json!({"path":"/tree/named"}),
            ..draft(t)
        }
        .seal()
        .unwrap()
    };
    let audited = draft(3).seal().unwrap();
    let path_only = Draft {
        body: json!({"op":"write","path":"/tree/named"}),
        subject: Subject::default(),
        producer: Producer {
            surface: Surface::Files,
            key: None,
        },
        ..draft(3)
    }
    .seal()
    .unwrap();
    let unrelated = Draft {
        body: json!({"op":"write","path":"/another/named"}),
        ..path_only.clone().into_draft()
    }
    .seal()
    .unwrap();
    let before = store
        .append(&[
            audited.clone(),
            path_only.clone(),
            unrelated.clone(),
            event(&call, 1, false),
        ])
        .unwrap()
        .high_water;
    let one = store.append(&[event(&call, 6, true)]).unwrap().high_water;
    let two = store
        .append(&[event(&concurrent, 2, false), event(&concurrent, 5, true)])
        .unwrap()
        .high_water;
    let mut view = store.snapshot().unwrap();
    let strata = view.strata(one, 20).unwrap();
    assert_eq!(strata.len(), 5);
    assert!(strata
        .windows(2)
        .all(|p| p[0].0.record.at >= p[1].0.record.at));
    assert!(strata.iter().all(|row| row.0.cursor <= one));
    assert_eq!(
        view.file_owner(audited.id(), before).unwrap().basis,
        Basis::Session
    );
    let owned = view.file_owner(audited.id(), one).unwrap();
    assert_eq!(owned.basis, Basis::ProcessSession);
    assert_eq!(owned.call.as_ref(), Some(&call));
    assert_eq!(owned.evidence.len(), 3);
    assert_eq!(
        view.file_owner(path_only.id(), one).unwrap().basis,
        Basis::NamedPath
    );
    assert_eq!(
        view.file_owner(unrelated.id(), one).unwrap().basis,
        Basis::Unowned
    );
    assert_eq!(view.effects_for_call(&call, one, 20).unwrap().len(), 2);
    for file in [&audited, &path_only] {
        let ambiguity = view.file_owner(file.id(), two).unwrap();
        assert_eq!(ambiguity.basis, Basis::Ambiguous);
        assert!(ambiguity.call.is_none());
    }
    assert!(view.effects_for_call(&call, two, 20).unwrap().is_empty());
}
