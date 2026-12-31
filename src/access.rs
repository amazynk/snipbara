//! What a screen reader finds in the window. The controls and the text of
//! every screen are collected while they are drawn, so each picture on screen
//! has its counterpart here. Nothing is collected without a screen reader.
use crate::{
    draw::{Canvas, Rect},
    media::Wake,
    ui::{Action, Controls},
};
use accesskit::{
    ActionData, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live, Node,
    NodeId, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_winit::Adapter;
use snipbara_engine::errors::told;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use winit::{event::WindowEvent, event_loop::ActiveEventLoop, window::Window};

const ROOT: NodeId = NodeId(0);
const NEWS: NodeId = NodeId(1);
const FIELD: NodeId = NodeId(2);
/// Three in a row, see `Time`.
const TIMES: u64 = 3;
const CONTROLS: u64 = 1 << 32;
const TEXTS: u64 = 1 << 33;
/// A clock or a playing clip changes with every frame.
const PACE: Duration = Duration::from_millis(500);

/// Places on the timeline that can move.
#[derive(Clone, Copy, PartialEq)]
pub enum Time {
    Start,
    Playhead,
    End,
}

/// Something with a value.
#[derive(Clone, Copy)]
pub enum Dial {
    Control(Action),
    Time(Time),
}

/// What someone asked for with a screen reader.
pub enum Ask {
    Press(Action),
    Focus(Action),
    /// Change a value by steps.
    Turn(Dial, i32),
    /// Set a value from 0 to 1.
    Put(Dial, f64),
    /// Replace the text being typed.
    Write(String),
}

/// Parts of the window that aren't buttons.
#[derive(Default)]
pub struct Extra<'a> {
    /// Read out when it changes, and whether it is an error.
    pub news: Option<(&'a str, bool)>,
    /// Text being typed and what it is for.
    pub field: Option<(&'a str, &'a str)>,
    /// Where each place on the timeline is, from 0 to 1 and by the clock.
    pub times: Vec<(Time, Rect, f64, String)>,
    /// The screen keeps changing on its own.
    pub busy: bool,
}

struct Door {
    on: Arc<AtomicBool>,
    asked: Sender<ActionRequest>,
    wake: Wake,
}

impl ActivationHandler for Door {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.on.store(true, Ordering::Release);
        (self.wake)();
        None
    }
}

impl DeactivationHandler for Door {
    fn deactivate_accessibility(&mut self) {
        self.on.store(false, Ordering::Release);
    }
}

impl ActionHandler for Door {
    fn do_action(&mut self, request: ActionRequest) {
        told(self.asked.send(request));
        (self.wake)();
    }
}

pub struct Reader {
    adapter: Adapter,
    on: Arc<AtomicBool>,
    asked: Receiver<ActionRequest>,
    /// The place of an action in here is its number for as long as we run.
    known: Vec<Action>,
    told: Option<Instant>,
    /// The controls at that time and what they were called.
    had: Vec<(Action, String)>,
}

impl Reader {
    /// The window must not be visible yet.
    pub fn new(events: &ActiveEventLoop, window: &Window, wake: &Wake) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let (send, asked) = mpsc::channel();
        let door = || Door {
            on: on.clone(),
            asked: send.clone(),
            wake: wake.clone(),
        };
        Self {
            adapter: Adapter::with_direct_handlers(events, window, door(), door(), door()),
            asked,
            known: vec![],
            told: None,
            had: vec![],
            on,
        }
    }

    pub fn event(&mut self, window: &Window, event: &WindowEvent) {
        self.adapter.process_event(window, event);
    }

    pub fn active(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    /// The first picture since a screen reader arrived is still missing.
    pub fn waiting(&self) -> bool {
        self.active() && self.told.is_none()
    }

    pub fn asks(&self) -> Vec<Ask> {
        self.asked.try_iter().filter_map(|r| self.ask(&r)).collect()
    }

    fn ask(&self, request: &ActionRequest) -> Option<Ask> {
        use accesskit::Action as A;
        let id = request.target_node;
        let action = id.0.checked_sub(CONTROLS);
        let action = action.and_then(|i| self.known.get(i as usize).copied());
        let dial = match id.0 {
            TIMES => Some(Dial::Time(Time::Start)),
            id if id == TIMES + 1 => Some(Dial::Time(Time::Playhead)),
            id if id == TIMES + 2 => Some(Dial::Time(Time::End)),
            _ => action.map(Dial::Control),
        };
        Some(match (request.action, &request.data) {
            (A::Click, _) => Ask::Press(action?),
            (A::Focus, _) => Ask::Focus(action?),
            (A::Increment, _) => Ask::Turn(dial?, 1),
            (A::Decrement, _) => Ask::Turn(dial?, -1),
            (A::SetValue, Some(ActionData::Value(text))) if id == FIELD => {
                Ask::Write(text.to_string())
            }
            (A::SetValue, Some(ActionData::NumericValue(v))) => Ask::Put(dial?, v / 100.),
            _ => return None,
        })
    }

    fn number(&mut self, action: Action) -> NodeId {
        let found = self.known.iter().position(|a| *a == action);
        let place = found.unwrap_or_else(|| {
            self.known.push(action);
            self.known.len() - 1
        });
        NodeId(CONTROLS + place as u64)
    }

    /// Describe what was just drawn.
    pub fn show(&mut self, c: &mut Canvas, controls: &Controls, extra: &Extra<'_>) {
        let Some(texts) = c.heard.take() else {
            return;
        };
        let same = self.had.len() == controls.items().len()
            && (self.had.iter().zip(controls.items()))
                .all(|((action, name), i)| *action == i.action && *name == i.name);
        if extra.busy && same && self.told.is_some_and(|t| t.elapsed() < PACE) {
            return;
        }
        self.had = (controls.items().iter())
            .map(|i| (i.action, i.name.clone()))
            .collect();
        self.told = Some(Instant::now());
        let scale = f64::from(c.scale);
        let bounds = |r: Rect| accesskit::Rect {
            x0: f64::from(r.x) * scale,
            y0: f64::from(r.y) * scale,
            x1: f64::from(r.right()) * scale,
            y1: f64::from(r.bottom()) * scale,
        };
        let mut parts: Vec<(Rect, NodeId, Node)> = vec![];
        let mut focus = ROOT;
        for item in controls.items() {
            let id = self.number(item.action);
            // Two places can lead to the same thing.
            if parts.iter().any(|(_, known, _)| *known == id) {
                continue;
            }
            let mut node = Node::new(if item.level.is_some() {
                Role::Slider
            } else {
                Role::Button
            });
            node.set_label(item.name.as_str());
            node.add_action(accesskit::Action::Focus);
            if let Some((level, label)) = &item.level {
                slide(&mut node, f64::from(*level), label.clone());
            } else {
                node.add_action(accesskit::Action::Click);
            }
            if let Some(on) = item.on {
                node.set_toggled(Toggled::from(on));
            }
            if !item.keys.is_empty() {
                node.set_keyboard_shortcut(item.keys.as_str());
            }
            // Whatever else is written on it.
            let mut about = vec![item.about.as_str()];
            about.extend(
                texts
                    .iter()
                    .filter(|(text, r)| {
                        item.rect.contains(r.mid())
                            && *text != item.keys
                            && !item.name.contains(text.as_str())
                    })
                    .map(|(text, _)| text.as_str()),
            );
            about.retain(|s| !s.is_empty());
            if !about.is_empty() {
                node.set_description(about.join(", "));
            }
            if controls.focus == Some(item.action) {
                focus = id;
            }
            parts.push((item.rect, id, node));
        }
        let news = extra.news.filter(|(s, _)| !s.is_empty());
        for (i, (text, r)) in texts.iter().enumerate() {
            let said = |s: &str| s.contains(text.trim().trim_end_matches('…'));
            if text.trim().is_empty()
                || controls.items().iter().any(|i| i.rect.contains(r.mid()))
                || news.is_some_and(|(s, _)| said(s))
                || extra.field.is_some_and(|(_, value)| said(value))
            {
                continue;
            }
            let mut node = Node::new(Role::Label);
            node.set_value(text.as_str());
            parts.push((*r, NodeId(TEXTS + i as u64), node));
        }
        for (time, r, at, clock) in &extra.times {
            let mut node = Node::new(Role::Slider);
            let (place, name) = match time {
                Time::Start => (0, "Start of the clip"),
                Time::Playhead => (1, "Playhead"),
                Time::End => (2, "End of the clip"),
            };
            node.set_label(name);
            slide(&mut node, at * 100., clock.clone());
            parts.push((*r, NodeId(TIMES + place), node));
        }
        // Top to bottom in rows, the way people read.
        parts.sort_by(|(a, ..), (b, ..)| {
            let row = |r: &Rect| (r.mid().1 / 16.).round();
            row(a).total_cmp(&row(b)).then(a.x.total_cmp(&b.x))
        });
        if let Some((name, value)) = extra.field {
            let mut node = Node::new(Role::TextInput);
            node.set_label(name);
            node.set_value(value);
            node.add_action(accesskit::Action::SetValue);
            let (w, h) = c.size();
            let r = crate::draw::rect(0., h - 60., w, 60.);
            parts.push((controls.field.unwrap_or(r), FIELD, node));
            if focus == ROOT {
                focus = FIELD;
            }
        }
        if let Some((text, error)) = news {
            let mut node = Node::new(Role::Label);
            node.set_value(text);
            node.set_live(if error { Live::Assertive } else { Live::Polite });
            let (w, h) = c.size();
            parts.push((crate::draw::rect(0., h - 60., w, 60.), NEWS, node));
        }
        let mut root = Node::new(Role::Window);
        root.set_label("Snipbara");
        root.set_children(parts.iter().map(|(_, id, _)| *id).collect::<Vec<_>>());
        let mut nodes = vec![(ROOT, root)];
        nodes.extend(parts.into_iter().map(|(r, id, mut node)| {
            node.set_bounds(bounds(r));
            (id, node)
        }));
        self.adapter.update_if_active(|| TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(ROOT)),
            tree_id: TreeId::ROOT,
            focus,
        });
    }
}

fn slide(node: &mut Node, percent: f64, label: String) {
    node.set_numeric_value(percent);
    node.set_min_numeric_value(0.);
    node.set_max_numeric_value(100.);
    node.set_value(label);
    node.add_action(accesskit::Action::Increment);
    node.add_action(accesskit::Action::Decrement);
    node.add_action(accesskit::Action::SetValue);
}
