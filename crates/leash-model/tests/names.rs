//! Ids and vocabularies: one spelling each, and nothing unknown gets in.

use leash_model::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn assigned_ids_sort_by_time(a in 0u64..1 << 47, b in 0u64..1 << 47, x: u128, y: u128) {
        prop_assume!(a < b);
        prop_assert!(AgentId::assign(a, x) < AgentId::assign(b, y));
    }

    #[test]
    fn assigned_ids_read_back(ms in 0u64..1 << 48, random: u128) {
        let id = HostId::assign(ms, random);
        prop_assert_eq!(id.as_str().parse::<HostId>().unwrap(), id);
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
        let host = HostId::assign(1, 1);
        prop_assert_ne!(SessionId::of(&a, &b, &host), SessionId::of(&c, &d, &host));
    }
}

#[test]
fn a_wrong_prefix_is_refused() {
    let session = SessionId::of("codex", "1", &HostId::assign(1, 1));
    assert!(matches!(
        session.as_str().parse::<RecordId>(),
        Err(IdError::Prefix { .. })
    ));
    assert!(matches!(
        "rc_12".parse::<RecordId>(),
        Err(IdError::Malformed(_))
    ));
    assert!(matches!("zz_12".parse::<AnyId>(), Err(IdError::Unknown(_))));
    let lower = HostId::assign(1_700_000_000_000, 7)
        .to_string()
        .to_lowercase();
    assert!(
        lower.parse::<HostId>().is_err(),
        "a second spelling of one id"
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
