mod support;
use leash_model::{Draft, Grade, HostId, Kind, Plane, Producer, Subject, Surface};
use leash_store::{EmbeddingModel, Store};
use serde_json::json;

#[test]
fn local_vectors_are_model_scoped_and_withheld_text_is_excluded() {
    let db = support::Database::new();
    let model =
        EmbeddingModel::read(&b"4 2\nboat 1 0\nsail 0.96 0.01\nsoil 0 1\nroot 0.01 0.99\n"[..])
            .unwrap();
    assert_eq!(model.embed("UNLISTED"), None);
    assert_ne!(model.embed("boat").unwrap(), model.embed("soil").unwrap());
    assert!(EmbeddingModel::read(&b"2 3\nsoil 1 NaN 4\n"[..]).is_err());
    // The baseline workspace also supports PostgreSQL installations without pgvector.
    if !db
        .client()
        .query_one(
            "select exists(select from pg_available_extensions where name='vector')",
            &[],
        )
        .unwrap()
        .get::<_, bool>(0)
    {
        return;
    }
    let mut store = Store::open(&db.url()).unwrap();
    let at = "2026-01-10T12:00:00Z".parse().unwrap();
    let host = HostId::assign(at, [2; 10]).unwrap();
    let row = |term, secret| {
        Draft {
            kind: Kind::Prompt,
            plane: Plane::Intent,
            at,
            seen: at,
            host: host.clone(),
            producer: Producer {
                surface: Surface::Transcript,
                key: None,
            },
            subject: Subject::default(),
            refs: vec![],
            body: json!({"text":term,"secret":secret}),
            grade: Grade::Observed,
            raw: None,
            source: None,
            receipt: None,
        }
        .seal()
        .unwrap()
    };
    let first = row("boat", false);
    let before = store
        .append(std::slice::from_ref(&first))
        .unwrap()
        .high_water;
    let last = store
        .append(&[
            row("soil", false),
            row("sail", true),
            row("unlisted", false),
        ])
        .unwrap()
        .high_water;
    assert_eq!(store.index_vectors(&model).unwrap(), 2);
    assert_eq!(store.index_vectors(&model).unwrap(), 0);
    let mut snap = store.snapshot().unwrap();
    let query = model.embed("sail").unwrap();
    let hits = snap.search_vectors(&model.id, &query, last, 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].record.id(), first.id());
    assert_eq!(
        snap.search_vectors(&model.id, &query, before, 10)
            .unwrap()
            .len(),
        1
    );
}
