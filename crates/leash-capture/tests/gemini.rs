#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;
use leash_model::{HostId, Kind, Timestamp};
use leash_store::{Archive, Cursor, Store};
use serde_json::json;

#[test]
fn gemini_rewritten_messages_keep_one_call_and_distinguish_approval_from_result() {
    for extension in ["json", "jsonl"] {
        let db = support::Database::new();
        let mut store = Store::open(&db.url()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let archive = Archive::open(dir.path().join("archive")).unwrap();
        let path = dir.path().join(format!("garden.{extension}"));
        let at = "2025-06-01T20:00:00Z".parse::<Timestamp>().unwrap();
        let host = HostId::assign(at, [5; 10]).unwrap();
        let meta = json!({"sessionId":"garden","projectHash":"green","startTime":at});
        let user =
            json!({"id":"one","type":"user","timestamp":at,"content":[{"text":"Name a flower"}]});
        let ask = json!({"id":"two","type":"gemini","timestamp":at,"toolCalls":[{"id":"plant","name":"write_file","status":"awaiting_approval"}]});
        let mut end = ask.clone();
        end["toolCalls"][0]["status"] = json!("success");
        end["toolCalls"][0]["resultDisplay"] =
            json!({"fileDiff":"invented patch","filePath":"flower"});
        end["tokens"] = json!({"input":12,"cached":4,"tool":2,"output":3,"thoughts":1});
        let content = if extension == "json" {
            let mut old = meta;
            old["messages"] = json!([user, ask, end]);
            old.to_string()
        } else {
            [meta, user, ask, end, json!({"$rewindTo":"one"})]
                .iter()
                .map(|v| format!("{v}\n"))
                .collect()
        };
        std::fs::write(&path, content).unwrap();
        for fresh in [6, 0] {
            let report =
                leash_capture::gemini::import(&path, &host, at, &archive, &mut store).unwrap();
            assert_eq!(report.new_records, fresh);
        }
        let rows = store
            .snapshot()
            .unwrap()
            .records_after(Cursor(0), 20)
            .unwrap();
        assert_eq!(
            rows.iter()
                .filter(|r| r.record.kind == Kind::ToolCall)
                .count(),
            1
        );
        let edit = &rows
            .iter()
            .find(|r| r.record.kind == Kind::FsObservation)
            .unwrap()
            .record;
        assert_eq!(edit.body["path"], "flower");
        let bytes = archive.read(edit.raw.as_ref().unwrap()).unwrap();
        assert!(std::str::from_utf8(&bytes)
            .unwrap()
            .contains("invented patch"));
        let usage = &rows
            .iter()
            .find(|r| r.record.kind == Kind::Usage)
            .unwrap()
            .record;
        assert_eq!(usage.body["tin"], 10);
        assert_eq!(usage.body["tout"], 4);
        assert_eq!(usage.body["tcr"], 4);
    }
}
