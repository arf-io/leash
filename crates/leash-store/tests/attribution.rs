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
    let identity = leash_model::FileId::inode(&host, 11, 29);
    let file_ref = || {
        vec![Ref {
            kind: RefKind::About,
            to: identity.clone().into(),
        }]
    };
    let scan = |t, op| {
        Draft {
            body: json!({"op":op,"path":"/tree/unnamed","source":"scan"}),
            subject: Subject::default(),
            producer: Producer {
                surface: Surface::Files,
                key: None,
            },
            refs: file_ref(),
            ..draft(t)
        }
        .seal()
        .unwrap()
    };
    let audited = Draft {
        refs: file_ref(),
        ..draft(3)
    }
    .seal()
    .unwrap();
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
    drop(view);
    let first = scan(0, "create");
    let held = scan(8, "write");
    let held_cursor = store.append(&[first, held.clone()]).unwrap().high_water;
    let mut view = store.snapshot().unwrap();
    assert_eq!(
        view.file_owner(held.id(), held_cursor).unwrap().basis,
        Basis::Ambiguous
    );
    drop(view);
    let next = ToolCallId::of(&session, "next");
    let write = Draft {
        refs: file_ref(),
        ..draft(10)
    }
    .seal()
    .unwrap();
    let later = scan(20, "write");
    let cursor = store
        .append(&[
            event(&next, 9, false),
            write.clone(),
            event(&next, 11, true),
            later.clone(),
        ])
        .unwrap()
        .high_water;
    let mut view = store.snapshot().unwrap();
    let owner = view.file_owner(later.id(), cursor).unwrap();
    assert_eq!(owner.basis, Basis::CorroboratedAudit);
    assert_eq!(owner.call.as_ref(), Some(&next));
    assert!(owner.evidence.contains(write.id()));
    assert_eq!(view.effects_for_call(&next, cursor, 20).unwrap().len(), 2);
    drop(view);
    let unresolved = Draft {
        subject: Subject::default(),
        refs: vec![],
        ..draft(12)
    }
    .seal()
    .unwrap();
    let ambiguous = store.append(&[unresolved]).unwrap().high_water;
    let mut view = store.snapshot().unwrap();
    assert_eq!(
        view.file_owner(later.id(), ambiguous).unwrap().basis,
        Basis::Ambiguous
    );
    assert_eq!(
        view.file_owner(later.id(), cursor).unwrap().basis,
        Basis::CorroboratedAudit
    );
    drop(view);
    let session_write = Draft {
        refs: file_ref(),
        ..draft(25)
    }
    .seal()
    .unwrap();
    let final_scan = scan(30, "write");
    let water = store
        .append(&[session_write.clone(), final_scan.clone()])
        .unwrap()
        .high_water;
    let owner = store
        .snapshot()
        .unwrap()
        .file_owner(final_scan.id(), water)
        .unwrap();
    assert_eq!(owner.basis, Basis::CorroboratedSession);
    assert_eq!(owner.session.as_ref(), Some(&session));
    assert!(owner.call.is_none() && owner.evidence.contains(session_write.id()));
    let other_session = SessionId::of("other", "second", &host);
    let second_writer = Draft {
        subject: Subject {
            session: Some(other_session),
            ..Subject::default()
        },
        refs: file_ref(),
        ..draft(26)
    }
    .seal()
    .unwrap();
    let mixed = store.append(&[second_writer]).unwrap().high_water;
    assert_eq!(
        store
            .snapshot()
            .unwrap()
            .file_owner(final_scan.id(), mixed)
            .unwrap()
            .basis,
        Basis::Ambiguous
    );

    // Another call merely names the path while the scanner reads it. The
    // audited write happened earlier and has a session but no call.
    let hinted = ToolCallId::of(&session, "hint");
    let mut opening = event(&hinted, 37, false).into_draft();
    opening.body = json!({"path":"/tree/unnamed"});
    let held_again = scan(40, "write");
    let audited_again = Draft {
        refs: file_ref(),
        ..draft(35)
    }
    .seal()
    .unwrap();
    let mark = store
        .append(&[
            audited_again,
            opening.seal().unwrap(),
            event(&hinted, 41, true),
            held_again.clone(),
        ])
        .unwrap()
        .high_water;
    let owner = store
        .snapshot()
        .unwrap()
        .file_owner(held_again.id(), mark)
        .unwrap();
    assert_eq!(owner.basis, Basis::CorroboratedSession);
    assert!(
        owner.call.is_none(),
        "a path hint attributed a session-only write to a later call"
    );
    for (start, end, when) in [(50, 60, 50), (70, 80, 80)] {
        let latest = scan(end, "write");
        let evidence = Draft {
            refs: file_ref(),
            ..draft(start + 2)
        }
        .seal()
        .unwrap();
        let mark = store
            .append(&[scan(start, "write"), evidence, latest.clone()])
            .unwrap()
            .high_water;
        let tied = Draft {
            refs: file_ref(),
            ..draft(when)
        }
        .seal()
        .unwrap();
        let tied_cursor = store.append(&[tied]).unwrap().high_water;
        let mut view = store.snapshot().unwrap();
        assert_eq!(
            view.file_owner(latest.id(), tied_cursor).unwrap().basis,
            Basis::Ambiguous
        );
        assert_eq!(
            view.file_owner(latest.id(), mark).unwrap().basis,
            Basis::CorroboratedSession
        );
    }
}
