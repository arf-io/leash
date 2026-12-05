//! Ids and vocabularies: one spelling each, and nothing unknown gets in.

use leash_model::*;
use proptest::prelude::*;

const LAST_MICROS: i64 = 253_402_300_799_999_999;

fn at(micros: i64) -> Timestamp {
    Timestamp::from_unix_micros(micros).unwrap()
}

fn host(n: u8) -> HostId {
    HostId::assign(at(1), [n; 10]).unwrap()
}

proptest! {
    #[test]
    fn assigned_ids_sort_by_time(a in 0..=LAST_MICROS, b in 0..=LAST_MICROS, x: [u8; 10], y: [u8; 10]) {
        prop_assume!(a / 1000 < b / 1000);
        prop_assert!(AgentId::assign(at(a), x).unwrap() < AgentId::assign(at(b), y).unwrap());
    }

    #[test]
    fn assigned_ids_read_back(micros in 0..=LAST_MICROS, random: [u8; 10]) {
        let id = HostId::assign(at(micros), random).unwrap();
        prop_assert_eq!(id.as_str().parse::<HostId>().unwrap(), id);
    }

    #[test]
    fn every_bit_of_the_randomness_counts(x: [u8; 10], y: [u8; 10]) {
        prop_assume!(x != y);
        prop_assert_ne!(AgentId::assign(at(1), x).unwrap(), AgentId::assign(at(1), y).unwrap());
    }

    #[test]
    fn no_text_is_accepted_in_two_spellings(s in "(rc_|ag_|cm_|zz_)?[0-9a-fA-F]{0,66}") {
        if let Ok(id) = s.parse::<AnyId>() {
            prop_assert_eq!(id.as_str(), s);
        }
    }

    #[test]
    fn derived_ids_keep_their_parts_apart(a in ".{0,8}", b in ".{0,8}", c in ".{0,8}", d in ".{0,8}") {
        prop_assume!((&a, &b) != (&c, &d));
        let host = host(1);
        prop_assert_ne!(SessionId::of(&a, &b, &host), SessionId::of(&c, &d, &host));
    }
}

#[test]
fn a_wrong_prefix_is_refused() {
    let session = SessionId::of("codex", "1", &host(1));
    assert!(matches!(
        session.as_str().parse::<RecordId>(),
        Err(IdError::Prefix { .. })
    ));
    assert!(matches!(
        "rc_12".parse::<RecordId>(),
        Err(IdError::Malformed(_))
    ));
    assert!(matches!("zz_12".parse::<AnyId>(), Err(IdError::Unknown(_))));
    let lower = host(7).to_string().to_lowercase();
    assert!(
        lower.parse::<HostId>().is_err(),
        "a second spelling of one id"
    );
}

#[test]
fn an_id_is_not_assigned_before_1970() {
    assert!(matches!(
        AgentId::assign(at(-1), [0; 10]),
        Err(IdError::BeforeEpoch(_))
    ));
}

#[test]
fn the_history_pack_is_one_id_for_ever() {
    assert_eq!(
        PackId::history().to_string(),
        "pk_00000000000000000000000001"
    );
    assert_eq!(
        PackId::history().as_str().parse::<PackId>().unwrap(),
        PackId::history()
    );
}

#[test]
fn every_prefix_is_different() {
    let all = AnyId::PREFIXES;
    for (i, (p, _)) in all.iter().enumerate() {
        assert!(
            all[i + 1..].iter().all(|(q, _)| p != q),
            "{p} names two things"
        );
    }
    assert_eq!(all.len(), 28, "the data model lists 28 kinds of id");
}

#[test]
fn names_and_codes_read_back() {
    for k in Kind::ALL {
        assert_eq!(k.name().parse::<Kind>().as_ref(), Ok(k));
    }
    for p in Plane::ALL {
        assert_eq!(Plane::from_code(p.code()).as_ref(), Ok(p));
    }
    for g in Grade::ALL {
        assert_eq!(Grade::from_code(g.code()).as_ref(), Ok(g));
    }
    for r in RefKind::ALL {
        assert_eq!(RefKind::from_code(r.code()).as_ref(), Ok(r));
    }
    assert!("tool".parse::<Kind>().is_err());
    assert!(Plane::from_code(5).is_err());
}

#[test]
fn times_are_kept_in_utc_to_the_microsecond() {
    let t: Timestamp = "2026-12-03T16:31:07.123456789+02:00".parse().unwrap();
    assert_eq!(t.to_string(), "2026-12-03T14:31:07.123456Z");
    assert!("yesterday".parse::<Timestamp>().is_err());
    assert!(Timestamp::from_unix_micros(i64::MAX).is_err());
}
