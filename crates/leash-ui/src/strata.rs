//! Read-only time, lane and plane view for a bounded window of pack records.
use crate::store::{Entry, Store, Value};
use crate::tokens::agent_identity;
use leash_model::Timestamp;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;

const PLANES: [&str; 5] = ["intent", "mind", "hands", "world", "proof"];

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    match value.at(&[field]) {
        Some(Value::Text(s)) => s,
        _ => "",
    }
}

pub(crate) fn sample(agent: &str) -> Result<Value, serde_json::Error> {
    let sample: Json = serde_json::from_str(agent)?;
    let mut points = Vec::new();
    for plane in ["mind", "hands", "world"] {
        for row in sample["queries"][plane]["rows"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let data = &row["row"];
            points.push(json!({"record":row["key"],"at":data["at"],"plane":plane,"kind":data["kind"],
                "captured_grade":data["grade"],"agent":sample["queries"]["agent"]["single"]["agent"],"ordinal":0,"refs":[]}));
        }
    }
    points.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    Ok(Value::from_json(&json!({"items":points,"truncated":false})))
}

#[derive(Default)]
pub(crate) struct Strata {
    selected: String,
    plane: Option<usize>,
    redraw: bool,
    size: Option<(u16, u16)>,
    version: u64,
}

impl Strata {
    pub fn selected(&self) -> Option<&str> {
        (!self.selected.is_empty()).then_some(&self.selected)
    }
    pub fn enter(&mut self) {
        self.redraw = true;
        self.size = None;
    }
    pub fn commands(
        &mut self,
        store: &Store,
        template: &Json,
        size: (u16, u16),
        key: u8,
        sample: bool,
    ) -> Option<Json> {
        if !self.redraw
            && key == 0
            && self.size == Some(size)
            && !store.changed_since("strata", self.version)
        {
            return None;
        }
        self.redraw = false;
        let was_flat = self
            .size
            .is_some_and(|(cols, rows)| cols < 100 || rows < 30);
        self.size = Some(size);
        self.version = store.version();
        if key == b']' {
            self.plane = match self.plane {
                None => Some(0),
                Some(4) => None,
                Some(n) => Some(n + 1),
            };
        }
        if key == b'[' {
            self.plane = match self.plane {
                None => Some(4),
                Some(0) => None,
                Some(n) => Some(n - 1),
            };
        }
        let result = match store.entry("strata") {
            Some(Entry::Single(value)) => Some(value),
            _ => None,
        };
        let points = match result.and_then(|v| v.at(&["items"])) {
            Some(Value::List(v)) => v.as_slice(),
            _ => &[],
        };
        let visible: Vec<_> = points
            .iter()
            .filter(|p| self.plane.is_none_or(|n| text(p, "plane") == PLANES[n]))
            .collect();
        let pos = visible
            .iter()
            .position(|p| text(p, "record") == self.selected)
            .unwrap_or(0);
        let index = match key {
            b'j' => (pos + 1).min(visible.len().saturating_sub(1)),
            b'k' => pos.saturating_sub(1),
            _ => pos,
        };
        let focus = visible.get(index);
        self.selected = focus.map(|p| text(p, "record")).unwrap_or("").to_owned();
        let compact = size.0 < 100 || size.1 < 30;
        let mut chart = template.clone();
        let mut lines = Vec::new();
        let mut groups = BTreeMap::<(String, bool), Vec<[f64; 3]>>::new();
        let mut positions = BTreeMap::new();
        let lane = |p: &Value| {
            let name = text(p, "agent");
            if name.is_empty() {
                "unassigned".to_owned()
            } else {
                name.to_owned()
            }
        };
        let lanes: std::collections::BTreeSet<_> = points.iter().map(lane).collect();
        let lane_index: BTreeMap<_, _> =
            lanes.into_iter().enumerate().map(|(i, l)| (l, i)).collect();
        let micros = |p: &Value| {
            text(p, "at")
                .parse::<Timestamp>()
                .ok()
                .map(Timestamp::unix_micros)
        };
        let left = points.iter().filter_map(micros).min().unwrap_or(0);
        let right = points.iter().filter_map(micros).max().unwrap_or(left);
        if !compact {
            for (n, plane) in PLANES.iter().enumerate() {
                if self.plane.is_some_and(|i| i != n) {
                    continue;
                }
                let y = 9. - 4.5 * n as f64;
                lines.push(json!({"points":[[-11.,y,-4.2],[11.,y,-4.2],[11.,y,4.2],[-11.,y,4.2],[-11.,y,-4.2]],"strip":true,"color":"#394258"}));
                for point in visible.iter().filter(|p| text(p, "plane") == *plane) {
                    let lane = lane_index[&lane(point)];
                    let ordinal = match point.at(&["ordinal"]) {
                        Some(Value::Int(v)) => (*v).max(0) as usize,
                        _ => lane,
                    };
                    let ink = agent_identity(ordinal).hue;
                    let color = format!("#{:02x}{:02x}{:02x}", ink.r, ink.g, ink.b);
                    let x = if right == left {
                        0.
                    } else {
                        -11. + 22. * (micros(point).unwrap_or(left) - left) as f64
                            / (right - left) as f64
                    };
                    let z = if lane_index.len() < 2 {
                        0.
                    } else {
                        -3.5 + 7. * lane as f64 / (lane_index.len() - 1) as f64
                    };
                    let pos = [x, y, z];
                    let id = text(point, "record");
                    positions.insert(id, pos);
                    groups
                        .entry((color, id == self.selected))
                        .or_default()
                        .push(pos);
                }
            }
            for point in &visible {
                let Some(Value::List(refs)) = point.at(&["refs"]) else {
                    continue;
                };
                let Some(start) = positions.get(text(point, "record")) else {
                    continue;
                };
                for edge in refs {
                    if let Some(end) = positions.get(text(edge, "to")) {
                        lines.push(json!({"points":[start,end],"color":if self.selected==text(point,"record") || self.selected==text(edge,"to") {"#eef2fb"}else{"#59697e"}}));
                    }
                }
            }
        }
        chart["lines"] = json!(lines);
        chart["points"]=json!(groups.into_iter().map(|((color,focus),points)| json!({"points":points,"color":if focus{"#ffffff".to_owned()}else{color},"worldRadius":if focus{0.44}else{0.2}})).collect::<Vec<_>>());
        let detail = focus
            .map(|p| {
                format!(
                    "{}  ·  {}  ·  {}  ·  {}\n{}",
                    text(p, "at"),
                    text(p, "plane"),
                    text(p, "kind"),
                    match text(p, "grade") {
                        "" => format!("reported {}", text(p, "captured_grade")),
                        checked => checked.to_owned(),
                    },
                    text(p, "record")
                )
            })
            .unwrap_or_else(|| {
                if result.is_none() {
                    "Waiting for the pack graph…".into()
                } else {
                    "No records in this window.".into()
                }
            });
        let flat = if compact {
            let mut rows = vec!["Flat view · the 3D view needs 100 × 30".into()];
            let depth = usize::from(size.1.saturating_sub(8)).max(1);
            let first = index.saturating_sub(depth / 2);
            for (i, p) in visible.iter().enumerate().skip(first).take(depth) {
                rows.push(format!(
                    "{} {:5}  {:18}  {}",
                    if i == index { "›" } else { " " },
                    text(p, "plane"),
                    text(p, "kind"),
                    text(p, "at").get(11..19).unwrap_or("")
                ));
            }
            rows.join("\n")
        } else {
            String::new()
        };
        let range = self.plane.map(|n| PLANES[n]).unwrap_or("all planes");
        let title = format!(
            "L E A S H    /    {}Strata    ·    {}   ·   {} records",
            if sample { "sample  /  " } else { "" },
            range,
            visible.len()
        );
        let mut commands = Vec::new();
        if !compact {
            commands.push(chart);
        } else if !was_flat {
            commands.push(json!({"op":"remove","id":"strata"}));
        }
        commands.extend([
            json!({"op":"label","id":"strata-title","text":title,"foreground":"#eef2fb"}),
            json!({"op":"label","id":"flat","text":flat,"foreground":"#b4bfd6"}),
            json!({"op":"label","id":"strata-selection","text":detail,"foreground":"#d7dff1"}),
        ]);
        Some(Json::Array(commands))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        host::{ManualClock, SceneHost},
        store::Change,
    };
    #[test]
    fn navigation_and_resize_update_the_retained_strata_scene() {
        let scene = include_str!("../../../screens/strata/strata.scene.json");
        let doc: Json = serde_json::from_str(scene).unwrap();
        let template = doc["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == "strata")
            .unwrap();
        let mut state = Strata::default();
        let mut store = Store::new();
        store
            .apply(&[Change::Single {
                name: "strata".into(),
                value: sample(include_str!(
                    "../../leash-testkit/sample/tidewatch/agent.json"
                ))
                .unwrap(),
            }])
            .unwrap();
        let mut host = SceneHost::new().unwrap();
        host.load_document(scene).unwrap();
        let clock = ManualClock::new(0);
        let commands = state
            .commands(&store, template, (200, 56), 0, true)
            .unwrap();
        assert!(commands[0]["points"]
            .as_array()
            .is_some_and(|v| !v.is_empty()));
        let selected = state.selected.clone();
        host.apply_commands(&commands.to_string()).unwrap();
        let wide = host.step_render(&clock, (200, 56)).unwrap();
        assert!((0..wide.rows).any(|y| wide.row_text(y).contains("sample  /  Strata")));
        assert!(state
            .commands(&store, template, (200, 56), 0, true)
            .is_none());
        let commands = state
            .commands(&store, template, (84, 26), b'j', true)
            .unwrap();
        assert_ne!(state.selected, selected);
        host.apply_commands(&commands.to_string()).unwrap();
        let compact = host.step_render(&clock, (84, 26)).unwrap();
        assert!((0..compact.rows).any(|y| compact.row_text(y).contains("Flat view")));
        assert!((0..compact.rows).all(|y| !compact
            .row_text(y)
            .chars()
            .any(|c| ('\u{2800}'..='\u{28ff}').contains(&c))));
        state
            .commands(&store, template, (84, 26), b']', true)
            .unwrap();
        assert_eq!(state.plane, Some(0));
        let wide = state
            .commands(&store, template, (200, 56), b'[', true)
            .unwrap();
        host.apply_commands(&wide.to_string()).unwrap();
        let restored = host.step_render(&clock, (200, 56)).unwrap();
        assert!((0..restored.rows).any(|y| restored
            .row_text(y)
            .chars()
            .any(|c| ('\u{2800}'..='\u{28ff}').contains(&c))));
    }
}
