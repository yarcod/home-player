use crate::components::cards::Card;
use crate::model::Row;
use crate::nav::Focus;
use leptos::*;

#[component]
/// `focus` is passed as a signal rather than as resolved booleans so that
/// moving focus updates classes in place instead of re-rendering the row.
/// Re-rendering recreates every card, which resets the track's scrollLeft to
/// zero — and the smooth scroll then animates from the far left of the row
/// instead of from where you actually were.
pub fn ContentRow(
    row: Row,
    base: String,
    row_index: usize,
    focus: RwSignal<Focus>,
    on_select: Callback<usize>,
    on_hover: Callback<usize>,
    /// Focus has gone somewhere above the rows (the search button), so no
    /// card looks focused though `focus` still marks where it will return.
    #[prop(optional, into)]
    away: MaybeSignal<bool>,
) -> impl IntoView {
    let style = row.card_style.clone();
    let items = row.items.clone();
    let active = Signal::derive(move || {
        let f = focus.get();
        !f.on_hero && f.row == row_index && !away.get()
    });
    view! {
        <section class="content-row" data-testid="content-row">
            <h2 class="row-title" class:active=move || active.get()>{move || crate::i18n::row_title(&row)}</h2>
            <div class="row-track">
                {items.into_iter().enumerate().map(|(idx, item)| {
                    let focused = Signal::derive(move || {
                        let f = focus.get();
                        !f.on_hero && f.row == row_index && f.col == idx && !away.get()
                    });
                    let on_click = Callback::new(move |_| on_select.call(idx));
                    let on_hover = Callback::new(move |_| on_hover.call(idx));
                    view! { <Card item base=base.clone() style=style.clone() focused on_click on_hover /> }
                }).collect_view()}
            </div>
        </section>
    }
}
