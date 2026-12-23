//! The Messages pane lines of the criteria plot, the vector plot and the
//! freebody display, and what a freebody is taken of.

use super::freebody::{self, Balance, Freebody};
use super::{criteria, vectorplot};
use crate::entity::Kind;
use crate::settings::Pane;
use crate::state::AppState;
use sf_model::{Id, ResultSet};
use std::collections::BTreeSet;

/// The freebody the selection asks for: the selected elements, else those of
/// the selected groups, else those of the active group. Selected grids are the
/// ones summed.
pub fn chosen(s: &AppState) -> Result<Freebody, String> {
    let model = &s.doc.model;
    let of = |kind: Kind| {
        s.doc
            .selection
            .items
            .iter()
            .filter(move |r| r.kind == kind)
            .map(|r| r.id)
    };
    let mut elements: BTreeSet<Id> = of(Kind::Element)
        .filter(|id| model.elements.contains_key(id))
        .collect();
    if elements.is_empty() {
        elements = of(Kind::Group)
            .filter_map(|id| model.groups.get(&id))
            .flat_map(|g| g.elements.iter().copied())
            .collect();
    }
    if elements.is_empty() {
        if let Some(g) = s.doc.active.group.and_then(|id| model.groups.get(&id)) {
            elements.clone_from(&g.elements);
        }
    }
    if elements.is_empty() {
        return Err(
            "Freebody Display: select the elements (or a group) to cut free first.".to_string(),
        );
    }
    Ok(Freebody {
        elements,
        nodes: of(Kind::Node).collect(),
    })
}

fn current(s: &AppState) -> Option<(u32, &ResultSet)> {
    crate::panes::postprocessing::current_set(s)
}

fn display(s: &AppState) -> Option<&crate::gfx::geometry::ResultDisplay> {
    s.views
        .get(s.active_view.min(s.views.len().saturating_sub(1)))
        .map(|v| &v.viewport.display)
}

/// The freebody shown in the active window, worked out.
pub fn balance(s: &AppState) -> Result<Balance, String> {
    let shown = display(s).and_then(|d| d.freebody.as_ref());
    let fb = shown.ok_or("no freebody is shown")?;
    let (_, set) = current(s).ok_or("there are no results")?;
    let post = &s.settings.post;
    let point = (!post.freebody_auto_point).then_some(post.freebody_point);
    freebody::balance(&s.doc.model, set, fb, point)
}

/// The verdicts of the criteria plot in the active window.
pub fn verdicts(s: &AppState) -> Option<(String, u32, Vec<criteria::Verdict>)> {
    let d = display(s).filter(|d| d.criteria)?;
    let (id, set) = current(s)?;
    let vector = match &d.vector {
        Some(name) => set.vector(name),
        None => set.vectors.first(),
    }?;
    let verdicts = criteria::evaluate(&s.doc.model, vector, s.settings.post.limits(), |_| true);
    Some((vector.name.clone(), id, verdicts))
}

/// Writes what the plots that are on show.
pub fn log(s: &mut AppState, criteria_too: bool, vectors_too: bool, freebody_too: bool) {
    let post = s.settings.post.clone();
    let number = |v: f64| post.value_format.value(v);
    if let Some((vector, id, verdicts)) = verdicts(s).filter(|_| criteria_too) {
        let line = criteria::summary(&verdicts, &vector, id, post.limits(), number);
        s.log.info(line);
    }
    if vectors_too && display(s).is_some_and(|d| d.vectors) {
        let found = current(s).map(|(id, set)| {
            let kind = post.vector_quantity;
            let list = vectorplot::arrows(&s.doc.model, set, kind, post.vector_face);
            (
                id,
                kind,
                list.map(|l| {
                    let largest = l.iter().map(|a| a.size).fold(0.0, f64::max);
                    (l.len(), largest)
                }),
            )
        });
        match found {
            Some((id, kind, Ok((count, largest)))) => s.log.info(format!(
                "Vector plot: {}, {count} arrows, largest {}, output set {id}.",
                kind.label(),
                number(largest)
            )),
            Some((_, _, Err(why))) => s.log.warn(format!("Vector plot: {why}.")),
            None => {}
        }
    }
    if freebody_too && display(s).is_some_and(|d| d.freebody.is_some()) {
        match balance(s) {
            Ok(b) => {
                for line in freebody::lines(&b, number) {
                    s.log.info(line);
                }
                for note in b.notes {
                    s.log.warn(format!("Freebody: {note}."));
                }
            }
            Err(why) => s.log.warn(format!("Freebody: {why}.")),
        }
        s.settings.layout.activate(Pane::Messages);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::EntityRef;
    use crate::post::Action;
    use crate::settings::Settings;

    fn run(s: &mut AppState, action: Action) {
        crate::panes::postprocessing::run(s, action);
    }

    fn logged(s: &AppState, what: &str) -> bool {
        s.log.entries.iter().any(|e| e.text.contains(what))
    }

    fn state() -> AppState {
        let mut s = AppState::new(Settings::default(), None);
        let model = crate::demo::model();
        let results = crate::demo::sample_results(&model);
        let mut doc = crate::document::Document::new(model, 5);
        doc.results = results;
        doc.activate_defaults();
        s.set_document(doc);
        s
    }

    #[test]
    fn criteria_replaces_the_contour_and_counts() {
        let mut s = state();
        run(&mut s, Action::ToggleContour);
        run(&mut s, Action::ToggleCriteria);
        let d = display(&s).cloned().unwrap_or_default();
        assert!(d.criteria && !d.contour);
        assert!(logged(&s, "elements fail"));
        let (_, _, found) = verdicts(&s).unwrap_or_default();
        assert!(!found.is_empty());
        run(&mut s, Action::ToggleContour);
        let d = display(&s).cloned().unwrap_or_default();
        assert!(d.contour && !d.criteria);
        assert!(verdicts(&s).is_none());
    }

    #[test]
    fn freebody_takes_the_selection_and_says_what_is_missing() {
        let mut s = state();
        run(&mut s, Action::ToggleFreebody);
        assert!(logged(&s, "select the elements"));
        let first = s.doc.model.elements.keys().next().copied().unwrap_or(0);
        s.doc.selection.items = [EntityRef::new(Kind::Element, first)].into();
        run(&mut s, Action::ToggleFreebody);
        assert!(display(&s).is_some_and(|d| d.freebody.is_some()));
        // The demonstration results hold no force balance.
        assert!(logged(&s, "no grid point force balance"));
        run(&mut s, Action::ToggleFreebody);
        assert!(display(&s).is_some_and(|d| d.freebody.is_none()));
    }

    #[test]
    fn the_vector_plot_reports_its_arrows() {
        let mut s = state();
        run(&mut s, Action::ToggleVectors);
        assert!(logged(&s, "Vector plot"));
    }
}
