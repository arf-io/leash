//! What a record's id promises: one spelling of the content, one id; other content, another id.

use leash_model::*;
use proptest::prelude::*;
use serde_json::{json, Map, Value};

fn host() -> HostId {
    HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [7; 10]).unwrap()
}

fn draft(body: Value) -> Draft {
    let line = b"{\"type\":\"prose\"}";
    Draft {
        kind: Kind::Prose,
        plane: Plane::Mind,
        at: "2026-12-03T14:31:07.000412Z".parse().unwrap(),
        seen: "2026-12-03T14:31:08Z".parse().unwrap(),
        host: host(),
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject {
            session: Some(SessionId::of("claude", "s-1", &host())),
            ..Subject::default()
        },
        refs: vec![
            Ref {
                kind: RefKind::PartOf,
                to: SessionId::of("claude", "s-1", &host()).into(),
            },
            Ref {
                kind: RefKind::CausedBy,
                to: RecordId::from_bytes_for_test(b"cause").into(),
            },
        ],
        body,
        raw: Some(Custody {
            blob: BlobId::of(b"whole file"),
            offset: 40,
            length: 16,
            slice: BlobId::of(line),
        }),
        source: Some(SourcePointer {
            path: "a.jsonl".into(),
            inode: Some(9),
            offset: 40,
        }),
        grade: Grade::Held,
        receipt: None,
    }
}

trait ForTest {
    fn from_bytes_for_test(bytes: &[u8]) -> RecordId;
}
impl ForTest for RecordId {
    fn from_bytes_for_test(bytes: &[u8]) -> RecordId {
        BlobId::of(bytes)
            .as_str()
            .replace("bl_", "rc_")
            .parse()
            .unwrap()
    }
}

/// What a change touches, and the change.
type Change = (&'static str, fn(&mut Draft));

fn id(d: Draft) -> RecordId {
    d.seal().unwrap().id().clone()
}

fn receipt() -> Receipt {
    Receipt {
        ledger: "home".into(),
        sequence: 1,
        leaf: "00".into(),
        signers: vec!["k1".into()],
        signed_at: "2026-12-03T15:00:00Z".parse().unwrap(),
    }
}

/// JSON as a producer might send it, without U+0000.
fn any_json() -> impl Strategy<Value = Value> {
    let text = "[^\\x00]{0,12}";
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        any::<f64>()
            .prop_filter("refused: too large to be exact", |f| f.abs() < 9e15)
            .prop_map(Value::from),
        text.prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 48, 6, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::btree_map(text, inner, 0..6)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

fn reversed(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .rev()
                .map(|(k, v)| (k.clone(), reversed(v)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(reversed).collect()),
        other => other.clone(),
    }
}

proptest! {
    #[test]
    fn canonical_form_is_json_and_stable(v in any_json()) {
        let once = canonical_json(&v).unwrap();
        let back: Value = serde_json::from_str(&once).unwrap();
        prop_assert_eq!(canonical_json(&back).unwrap(), once);
    }

    #[test]
    fn key_order_does_not_matter(v in any_json()) {
        prop_assert_eq!(canonical_json(&v).unwrap(), canonical_json(&reversed(&v)).unwrap());
    }

    #[test]
    fn a_record_reads_back_as_itself(v in any_json()) {
        let record = draft(v).seal().unwrap();
        let text = serde_json::to_string(&record).unwrap();
        let back: Record = serde_json::from_str(&text).unwrap();
        prop_assert_eq!(back.id(), record.id());
    }

    #[test]
    fn different_bodies_have_different_ids(a in any_json(), b in any_json()) {
        prop_assume!(canonical_json(&a).unwrap() != canonical_json(&b).unwrap());
        prop_assert_ne!(id(draft(a)), id(draft(b)));
    }

    #[test]
    fn a_timestamp_reads_back_as_itself(micros in -62_167_219_200_000_000i64..=253_402_300_799_999_999) {
        let t = Timestamp::from_unix_micros(micros).unwrap();
        prop_assert_eq!(t.to_string().parse::<Timestamp>().unwrap(), t);
    }
}

#[test]
fn numbers_have_one_spelling() {
    for same in [["1", "1.0"], ["100", "1e2"], ["0", "-0.0"], ["0.5", "5e-1"]] {
        let [a, b] = same.map(|s| canonical_json(&serde_json::from_str(s).unwrap()).unwrap());
        assert_eq!(a, b, "{same:?}");
    }
}

/// 2^53 + 1 is the first whole number a double cannot hold: read as a decimal, it becomes 2^53.
#[test]
fn a_decimal_too_large_to_be_exact_is_refused() {
    for text in [
        "9007199254740993.0",
        "9007199254740992.0",
        "-1e20",
        "18446744073709551616",
    ] {
        let value: Value = serde_json::from_str(text).unwrap();
        assert!(
            matches!(canonical_json(&value), Err(CanonicalError::Inexact(_))),
            "{text}"
        );
    }
    for exact in [
        "9007199254740993",
        "18446744073709551615",
        "-9223372036854775808",
    ] {
        let value: Value = serde_json::from_str(exact).unwrap();
        assert_eq!(canonical_json(&value).unwrap(), exact);
    }
}

/// A number in a body is a double. Digits past what a double holds are gone before there is a
/// record, so the two records hold one body and are told apart by their original bytes.
#[test]
fn the_id_covers_the_number_the_record_holds() {
    let [a, b] = ["0.1", "0.100000000000000001"].map(|n| serde_json::from_str::<Value>(n).unwrap());
    assert_eq!(a, b);
    let with = |body: &Value, line: &[u8]| {
        let mut d = draft(json!({ "cost": body }));
        d.raw.as_mut().unwrap().slice = BlobId::of(line);
        id(d)
    };
    assert_eq!(with(&a, b"one line"), with(&b, b"one line"));
    assert_ne!(
        with(&a, b"cost 0.1"),
        with(&b, b"cost 0.100000000000000001")
    );
}

/// The exact bytes are a promise: a change here gives every stored record a new id.
#[test]
fn the_canonical_form_is_pinned() {
    let mut d = draft(json!({"b": 1.0, "a": "é\n\"q\""}));
    d.subject = Subject::default();
    d.refs.clear();
    d.raw = None;
    d.grade = Grade::Observed;
    let host = host();
    let expected = format!(
        r#"{{"at":"2026-12-03T14:31:07.000412Z","body":{{"a":"é\u000a\"q\"","b":1}},"form":"leash.record.v1","host":"{host}","kind":"prose","offset":40,"plane":"mind","raw":null,"refs":[],"subject":{{}},"surface":"transcript"}}"#
    );
    assert_eq!(d.canonical_form().unwrap(), expected);
}

#[test]
fn every_covered_field_changes_the_id() {
    let base = id(draft(json!({"text": "hello"})));
    let changes: Vec<Change> = vec![
        ("kind", |d| d.kind = Kind::Thinking),
        ("plane", |d| {
            d.kind = Kind::Life;
            d.plane = Plane::World;
        }),
        ("at", |d| {
            d.at = "2026-12-03T14:31:07.000413Z".parse().unwrap()
        }),
        ("host", |d| {
            d.host = HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [8; 10]).unwrap()
        }),
        ("surface", |d| d.producer.surface = Surface::Wire),
        ("subject", |d| d.subject.session = None),
        ("refs", |d| {
            d.refs.pop();
        }),
        ("body", |d| d.body = json!({"text": "hello."})),
        ("raw", |d| {
            d.raw.as_mut().unwrap().slice = BlobId::of(b"other")
        }),
        ("offset", |d| d.source.as_mut().unwrap().offset = 41),
    ];
    for (field, change) in changes {
        let mut d = draft(json!({"text": "hello"}));
        change(&mut d);
        assert_ne!(id(d), base, "{field} is not covered");
    }
    // `plane` alone, on a kind that may sit on any plane.
    let on = |plane| {
        let mut d = draft(json!({}));
        (d.kind, d.plane) = (Kind::Life, plane);
        id(d)
    };
    assert_ne!(on(Plane::Intent), on(Plane::World));
}

/// INV-02 and INV-04: signing a record, or capturing the same thing again, keeps its id.
#[test]
fn a_second_capture_or_a_signature_keeps_the_id() {
    let base = id(draft(json!({})));
    let changes: Vec<Change> = vec![
        ("seen", |d| d.seen = "2027-01-01T00:00:00Z".parse().unwrap()),
        ("key", |d| d.producer.key = Some("k2".into())),
        ("grade and receipt", |d| {
            d.grade = Grade::Signed;
            d.receipt = Some(receipt());
        }),
        ("a grown transcript", |d| {
            d.raw.as_mut().unwrap().blob = BlobId::of(b"whole file, longer")
        }),
        ("a moved transcript", |d| {
            let s = d.source.as_mut().unwrap();
            s.path = "archived/a.jsonl".into();
            s.inode = Some(10);
        }),
        ("the order and repeats of refs", |d| {
            d.refs.reverse();
            d.refs.push(d.refs[0].clone());
        }),
    ];
    for (what, change) in changes {
        let mut d = draft(json!({}));
        change(&mut d);
        assert_eq!(id(d), base, "{what} changed the id");
    }
}

#[test]
fn a_grade_needs_its_evidence() {
    let mut d = draft(json!({}));
    d.raw = None;
    assert_eq!(d.clone().seal(), Err(SealError::NoBytes(Grade::Held)));
    for grade in [Grade::Signed, Grade::Witnessed] {
        d.grade = grade;
        assert_eq!(d.clone().seal(), Err(SealError::NoReceipt(grade)));
    }
    d.grade = Grade::Observed;
    assert!(d.seal().is_ok());
}

#[test]
fn a_kind_stays_on_its_plane() {
    let mut d = draft(json!({}));
    d.plane = Plane::World;
    assert!(matches!(d.seal(), Err(SealError::Plane { .. })));
}

#[test]
fn text_the_store_cannot_hold_is_refused() {
    assert_eq!(
        draft(json!({"t": "a\0b"})).seal(),
        Err(SealError::Canonical(CanonicalError::Nul))
    );
    assert_eq!(
        draft(json!({"a\0": 1})).seal(),
        Err(SealError::Canonical(CanonicalError::Nul))
    );
}

#[test]
fn a_changed_record_is_refused_when_read() {
    let mut v = serde_json::to_value(draft(json!({"text": "hello"})).seal().unwrap()).unwrap();
    v["body"]["text"] = json!("goodbye");
    let e = serde_json::from_value::<Record>(v).unwrap_err().to_string();
    assert!(e.contains("its content is"), "{e}");
}
