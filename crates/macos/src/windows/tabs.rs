//! Native tab groups, read through Accessibility. `tab_matching` says how macOS shows them
//! and when a window counts as a hidden tab.

use std::collections::HashMap;

use snappy_core::error::WindowError;
use snappy_core::geometry::Rect;
use snappy_platform::{TabGroup, WindowId};

use super::enumerate::listed_windows;
use super::registry;
use super::tab_matching::{MaybeTab, ShownTab};
use super::time_limit::TimeLimit;
use super::tracked::{Windows, answered_minimized, answered_window_facts, gone};
use crate::apps;
use crate::ax::{self, AxElement, AxError, answered, names};
use crate::messages::{WINDOW_GONE, unavailable};
use crate::space_visits;
use crate::thresholds::{AX_ENUMERATION_TIMEOUT, TAB_SCAN_LIMIT};

impl Windows {
    /// The tab groups, with a hidden tab Snappy has seen, of app `pid`. A scan that can't
    /// finish, because the app didn't answer or took longer than `TAB_SCAN_LIMIT`, says so,
    /// and what Snappy remembers of the app's tabs stays as it was.
    pub fn tab_groups(&mut self, pid: u32) -> Result<Vec<TabGroup>, WindowError> {
        if !ax::is_trusted() {
            return Ok(Vec::new());
        }
        {
            let registry = registry::lock(&self.registry);
            self.tabs.retain(|window| registry.get(window).is_some());
        }
        // No running app has a process ID past i32's range.
        let Ok(pid) = i32::try_from(pid) else {
            return Err(unavailable(WINDOW_GONE));
        };
        self.tab_groups_of(pid).map_err(gone)
    }

    /// Every read comes before tab memory changes, so a scan cut short changes nothing.
    fn tab_groups_of(&mut self, pid: i32) -> Result<Vec<TabGroup>, AxError> {
        let Some(app) = apps::running(pid) else {
            return Ok(Vec::new());
        };
        let facts = apps::facts(&app);
        let application = AxElement::application(pid, AX_ENUMERATION_TIMEOUT);
        let (true, Some(application)) = (facts.is_supported(), application) else {
            return Ok(Vec::new());
        };
        let scan = TimeLimit::starting_now(TAB_SCAN_LIMIT);
        let visit = space_visits::current();
        let listed = listed_windows(&application)?;
        let (on_list, off_list): (Vec<_>, Vec<_>) = registry::lock(&self.registry)
            .windows_of(pid)
            .into_iter()
            .partition(|(_, element)| listed.contains(element));

        // Hidden tabs are windows Snappy saw that the app no longer lists, though they are
        // still there and not minimized. Those Snappy can't tell from windows on another
        // Space aren't read at all.
        let mut maybe = Vec::new();
        for (id, element) in off_list
            .iter()
            .filter(|(id, _)| self.tabs.may_be_hidden(*id, visit))
        {
            scan.check()?;
            maybe.extend(hidden_tab_candidate(*id, element, &scan)?);
        }
        let mut minimized = Vec::new();
        for window in &listed {
            scan.check()?;
            minimized.push(answered_minimized(window)?);
        }
        let remembered = on_list.iter().any(|(id, _)| self.tabs.remembers(*id));
        if maybe.is_empty() && !remembered && minimized.iter().filter(|minimized| **minimized).count() < 2 {
            let seen: Vec<WindowId> = on_list.iter().map(|(id, _)| *id).collect();
            self.tabs.saw(&seen, visit);
            return Ok(Vec::new());
        }

        let mut shown = Vec::new();
        let mut alone = Vec::new();
        let mut shown_elements: HashMap<WindowId, (AxElement, Rect, usize)> = HashMap::new();
        for (element, minimized) in listed.iter().zip(minimized) {
            scan.check()?;
            let Some(frame) = answered(element.frame())? else {
                continue;
            };
            let id = self.identify(element, pid);
            match tab_count(element, &scan)? {
                Some(tabs) if tabs > 1 => {
                    if answered_window_facts(element)?.check().is_err() {
                        continue;
                    }
                    shown.push(ShownTab {
                        id,
                        frame,
                        tabs,
                        minimized,
                    });
                    shown_elements.insert(id, (element.clone(), frame, tabs));
                }
                _ if minimized => maybe.push(MaybeTab { id, frame, minimized }),
                _ => alone.push(id),
            }
        }

        Ok(self
            .tabs
            .groups(visit, &shown, &maybe, &alone)
            .into_iter()
            .filter(|(_, hidden)| !hidden.is_empty())
            .filter_map(|(shown, hidden)| {
                let (element, frame, tabs) = shown_elements.get(&shown)?;
                Some(TabGroup {
                    shown: self.describe(element, *frame, &facts),
                    tabs: *tabs,
                    hidden,
                })
            })
            .collect())
    }
}

/// A window its app no longer lists, read as a possible hidden tab. A minimized window isn't
/// one, and neither is a window with a tab bar of its own: only the tab showing in a group
/// has a tab bar, so that window is showing on another Space.
fn hidden_tab_candidate(
    id: WindowId,
    element: &AxElement,
    scan: &TimeLimit,
) -> Result<Option<MaybeTab>, AxError> {
    element.set_timeout(AX_ENUMERATION_TIMEOUT);
    let Some(frame) = answered(element.frame())? else {
        return Ok(None);
    };
    let candidate = !answered_minimized(element)? && tab_count(element, scan)?.is_none();
    Ok(candidate.then_some(MaybeTab {
        id,
        frame,
        minimized: false,
    }))
}

/// How many tabs the window's tab bar holds, when it has one. A window may have many
/// children, so the scan's limit is checked before each.
fn tab_count(window: &AxElement, scan: &TimeLimit) -> Result<Option<usize>, AxError> {
    let Some(children) = answered(window.elements_attribute(names::CHILDREN, AX_ENUMERATION_TIMEOUT))? else {
        return Ok(None);
    };
    for child in children {
        scan.check()?;
        if child.answered_string(names::ROLE)?.as_deref() == Some(names::TAB_GROUP_ROLE) {
            let tabs = answered(child.elements_attribute(names::TABS, AX_ENUMERATION_TIMEOUT))?;
            return Ok(tabs.map(|tabs| tabs.len()));
        }
    }
    Ok(None)
}
