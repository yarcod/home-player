use crate::components::cards::Card;
use crate::model::Row;
use leptos::*;

#[component]
pub fn ContentRow(
    row: Row,
    base: String,
    active: bool,
    focused_col: usize,
    on_select: Callback<usize>,
    on_browse: Option<Callback<()>>,
) -> impl IntoView {
    let title_cls = if active { "row-title active" } else { "row-title" };
    let style = row.card_style.clone();
    let items = row.items.clone();
    view! {
        <section class="content-row" data-testid="content-row">
            <h2 class=title_cls>{row.title.clone()}</h2>
            <div class="row-track">
                {items.into_iter().enumerate().map(|(idx, item)| {
                    let focused = active && idx == focused_col;
                    let on_click = Callback::new(move |_| on_select.call(idx));
                    view! { <Card item base=base.clone() style=style.clone() focused on_click /> }
                }).collect_view()}
                // A trailing entry rather than new navigation chrome: on a
                // remote you reach it by continuing right past the games you
                // already have, and with none installed the row is just this
                // card, which is a reasonable empty state.
                {on_browse.map(|cb| view! {
                    <div class="card landscape-inset browse-card" data-testid="browse-entry"
                         on:click=move |_| cb.call(())>
                        <div class="card-caption">
                            <span class="card-title">"Browse library"</span>
                            <span class="card-subtitle">"Everything you own"</span>
                        </div>
                    </div>
                })}
            </div>
        </section>
    }
}
