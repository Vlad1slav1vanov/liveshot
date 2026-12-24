mod general;
#[cfg(any(windows, target_os = "macos"))]
mod recording;
mod shortcuts;
mod text;
pub(super) use text::Label;

use super::*;
use Action::Setting;

const WIDE_EDGE: f32 = 24.;

pub(super) struct Layout {
    pub rows: Vec<Node>,
    pub header: Vec<Node>,
    pub height: f32,
}

#[derive(Clone, Copy)]
pub(super) enum Style {
    Tab(bool),
    Choice(bool),
    Toggle(bool),
    Button,
    Link,
    Shortcut(bool),
    Path(bool),
}

pub(super) struct Button {
    pub action: Action,
    pub style: Style,
    pub enabled: bool,
    pub label: Label,
    pub reveal: Option<Rect>,
}

impl Button {
    fn new(action: Action, label: &str, style: Style) -> Self {
        Self {
            action,
            label: Label::new(label),
            style,
            enabled: true,
            reveal: None,
        }
    }
    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(Clone, Copy)]
pub(super) enum Ink {
    Main,
    Muted,
    Error,
    Heading,
    Selected,
}

pub(super) enum Item {
    Card,
    Line,
    Brand(Label),
    Text(Label, Ink),
    Control(Button),
}
pub(super) struct Node {
    pub rect: Rect,
    pub item: Item,
}

impl Node {
    pub fn button(&self) -> Option<(Rect, &Button)> {
        if let Item::Control(b) = &self.item {
            Some((self.rect, b))
        } else {
            None
        }
    }

    pub fn screen(&self, scroll: f32, scale: f32) -> Rect {
        let r = self.rect;
        rect(
            r.left() * scale,
            (r.top() - scroll) * scale,
            r.width() * scale,
            r.height() * scale,
        )
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_xywh(x, y, w.max(1.), h.max(1.)).expect("finite layout coordinates")
}

impl Layout {
    pub fn targets(&self, scroll: f32, width: f32, height: f32, scale: f32) -> Vec<Target> {
        let mut targets = Vec::new();
        for (nodes, offset, group, top, bottom) in [
            (&self.header, 0., Group::Tabs, 0., HEADER.min(height)),
            (&self.rows, scroll, Group::Settings, HEADER, height),
        ] {
            let Some(clip) = Rect::from_ltrb(0., top * scale, width * scale, bottom * scale) else {
                continue;
            };
            for node in nodes {
                if let Some((_, b)) = node.button()
                    && let Some(bounds) = node.screen(offset, scale).intersect(&clip)
                    && bounds.width() > 0.
                    && bounds.height() > 0.
                {
                    targets.push(Target::button(bounds, b.action, group, b.enabled));
                }
            }
        }
        targets
    }
}

struct Builder<'a> {
    nodes: Vec<Node>,
    x: f32,
    y: f32,
    w: f32,
    scale: f32,
    fonts: &'a mut Fonts,
    view: &'a SettingsView,
}

impl Builder<'_> {
    fn push(&mut self, r: Rect, item: Item) {
        self.nodes.push(Node { rect: r, item });
    }
    fn text(&mut self, x: f32, y: f32, w: f32, label: &str, ink: Ink) {
        self.push(rect(x, y, w, 20.), Item::Text(Label::new(label), ink));
    }
    fn width(&mut self, label: &str, size: f32) -> f32 {
        (self.fonts.width(label, size * self.scale) / self.scale).ceil()
    }

    fn header(&mut self, width: f32) {
        const GAP: f32 = 8.;
        let tabs: Vec<_> = PAGES
            .iter()
            .map(|&(page, name)| {
                let mut tab =
                    Button::new(Action::Tab(page), name, Style::Tab(self.view.page == page));
                let w = tab
                    .label
                    .measure_tab(self.fonts, TAB_FONT_SIZE * self.scale);
                (tab, (w / self.scale).ceil())
            })
            .collect();
        let count = tabs.len() as f32;
        let total = tabs.iter().map(|(_, w)| w).sum::<f32>() + GAP * (count - 1.);
        let edge = self.x - 16.;
        let available = width - 2. * edge;
        let extra = ((available - total) / count).clamp(2., 32.);
        let block = total + extra * count;
        // Reserve the wider margins even below 560 so the logo cannot disappear as we grow.
        let mut x = if width - 2. * edge.max(WIDE_EDGE) >= block + 216. {
            self.push(
                rect(edge, 12., 44., 44.),
                Item::Brand(Label::new("Liveshot")),
            );
            width - edge - block
        } else {
            (width - block) / 2.
        };
        for (tab, w) in tabs {
            self.push(rect(x, 12., w + extra, 44.), Item::Control(tab));
            x += w + extra + GAP;
        }
    }

    fn card(&mut self, title: &str, build: impl FnOnce(&mut Self)) {
        self.text(self.x - 12., self.y, self.w, title, Ink::Heading);
        self.y += 28.;
        let top = self.y;
        let index = self.nodes.len();
        self.y += 4.;
        build(self);
        self.y += 4.;
        self.nodes.insert(
            index,
            Node {
                rect: rect(self.x - 16., top, self.w + 32., self.y - top),
                item: Item::Card,
            },
        );
        self.y += 20.;
    }
    fn line(&mut self) {
        self.push(rect(self.x, self.y, self.w, 1.), Item::Line);
        self.y += 1.;
    }

    fn paragraph(&mut self, label: &str, width: f32, ink: Ink) {
        for line in self.fonts.wrap(label, width * self.scale, 13. * self.scale) {
            self.text(self.x, self.y, width, line, ink);
            self.y += 18.;
        }
    }

    fn error_for(&mut self, start: usize) {
        let Some((a, message)) = &self.view.error else {
            return;
        };
        if self.nodes[start..]
            .iter()
            .any(|node| node.button().is_some_and(|(_, b)| b.action == *a))
        {
            self.paragraph(message, self.w, Ink::Error);
            self.y += 8.;
        }
    }

    fn row(&mut self, title: &str, hint: &str, controls: Vec<Button>) {
        let start = self.nodes.len();
        let button_widths: Vec<_> = controls
            .iter()
            .map(|button| {
                let w =
                    (button.label.normal(self.fonts, 14. * self.scale).width() / self.scale).ceil();
                match button.style {
                    Style::Toggle(_) => 52.,
                    Style::Shortcut(_) => (w + 32.).max(200.).min(self.w),
                    Style::Link => (w + 16.).max(44.),
                    Style::Choice(_) => (w + 36.).max(72.),
                    _ => w + 24.,
                }
            })
            .collect();
        let total: f32 = button_widths.iter().sum::<f32>() + (controls.len() - 1) as f32 * 8.;
        let label = self.width(title, 14.);
        let inline = label + 24. + total <= self.w && (hint.is_empty() || self.w - total > 240.);
        let tw = if inline { self.w - total - 16. } else { self.w };
        self.y += 10.;
        let top = self.y;
        if !title.is_empty() {
            if inline && hint.is_empty() {
                self.y += 8.;
            }
            self.text(self.x, self.y, tw, title, Ink::Main);
            self.y += 20.;
            if !hint.is_empty() {
                self.y += 2.;
                self.paragraph(hint, tw, Ink::Muted);
            }
            if !inline {
                self.y += 8.;
            }
        }
        let mut y = if inline {
            top + ((self.y - top - 36.) / 2.).max(0.)
        } else {
            self.y
        };
        let mut x = if inline {
            self.x + self.w - total
        } else {
            self.x
        };
        let stack = total > self.w;
        for (button, width) in controls.into_iter().zip(button_widths) {
            let w = if stack { self.w } else { width };
            self.push(rect(x, y, w, 36.), Item::Control(button));
            self.y = self.y.max(y + 36.);
            if stack {
                y += 40.;
            } else {
                x += width + 8.;
            }
        }
        self.y += 10.;
        self.error_for(start);
    }
}

pub(super) fn build(
    view: &SettingsView,
    fonts: &mut Fonts,
    width: f32,
    scale: f32,
    data: &Content<'_>,
) -> Layout {
    let edge = ((width - 820.) / 2.).max(if width < 560. { 16. } else { WIDE_EDGE });
    let mut b = Builder {
        nodes: vec![],
        x: edge + 16.,
        y: HEADER + 20.,
        w: (width - 2. * (edge + 16.)).max(64.),
        scale,
        fonts,
        view,
    };
    b.header(width);
    let header = std::mem::take(&mut b.nodes);
    if !data.notice.is_empty() {
        b.paragraph(data.notice, b.w, Ink::Error);
        b.y += 12.;
    }
    match view.page {
        General => b.general(data),
        #[cfg(any(windows, target_os = "macos"))]
        Recording => b.recording(data.profile),
        Shortcuts => b.shortcuts(data),
    }
    Layout {
        rows: b.nodes,
        header,
        height: b.y,
    }
}
