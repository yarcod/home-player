use crate::model::{Item, Row};

fn row<'a>(rows: &'a [Row], id: &str) -> Option<&'a Row> {
    rows.iter().find(|r| r.id == id)
}

fn first_item(rows: &[Row], id: &str) -> Option<Item> {
    row(rows, id).and_then(|r| r.items.first().cloned())
}

/// Implements the v1 binge-velocity priority table over backend-provided rows.
pub fn select_hero(rows: &[Row]) -> Option<Item> {
    // 1st: active binge — up-next item flagged binge by backend.
    if let Some(r) = row(rows, "up-next") {
        if let Some(it) = r.items.iter().find(|i| {
            i.metadata.get("binge").and_then(|v| v.as_bool()).unwrap_or(false)
        }) {
            return Some(it.clone());
        }
    }
    // 2nd: in-progress item from continue-watching.
    if let Some(r) = row(rows, "continue-watching") {
        if let Some(it) = r.items.iter().find(|i| {
            matches!(i.progress, Some(p) if p > 0.0 && p < 1.0)
        }) {
            return Some(it.clone());
        }
    }
    // 3rd: up-next first item.
    if let Some(it) = first_item(rows, "up-next") {
        return Some(it);
    }
    // 4th: recently-added (any row whose id starts with "recently-added").
    if let Some(r) = rows.iter().find(|r| r.id.starts_with("recently-added")) {
        if let Some(it) = r.items.first() {
            return Some(it.clone());
        }
    }
    // 5th: favorites.
    first_item(rows, "favorites")
}
