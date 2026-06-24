use crate::components::cards::Card;
use crate::model::Row;
use leptos::*;

#[component]
pub fn ContentRow(row: Row, base: String, active: bool, focused_col: usize) -> impl IntoView {
    let title_cls = if active { "row-title active" } else { "row-title" };
    let style = row.card_style.clone();
    let items = row.items.clone();
    view! {
        <section class="content-row" data-testid="content-row">
            <h2 class=title_cls>{row.title.clone()}</h2>
            <div class="row-track">
                {items.into_iter().enumerate().map(|(idx, item)| {
                    let focused = active && idx == focused_col;
                    view! { <Card item base=base.clone() style=style.clone() focused /> }
                }).collect_view()}
            </div>
        </section>
    }
}
