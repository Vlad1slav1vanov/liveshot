use super::super::redraw::PATCH_ALLOCATIONS;
use super::*;
use crate::window::surface::{copy_regions, copy_rgb};
use std::hint::black_box;

struct Bench {
    editor: Editor,
    canvas: Pixmap,
    preview: Preview,
    output: Vec<u32>,
    fonts: Fonts,
    targets: Vec<Target>,
    controls: Interaction,
}

impl Bench {
    fn new(w: u32, h: u32) -> Self {
        let mut bench = Self {
            editor: sample_editor(w, h),
            canvas: Pixmap::new(w, h).unwrap(),
            output: vec![0; (w * h) as usize],
            preview: Preview::default(),
            fonts: Fonts::default(),
            targets: Vec::new(),
            controls: Interaction::default(),
        };
        bench.frame();
        bench
    }

    // Exercise the same RGBA -> RGB writes as a reusable age-1 buffer.
    // OS scheduling and presenting the window are outside this measurement.
    fn frame(&mut self) {
        let damage = self
            .preview
            .render_with_controls(
                &mut self.canvas,
                &mut self.fonts,
                &self.editor,
                &mut self.targets,
                FrameOptions {
                    notice: "",
                    scale: 1.,
                    controls: &mut self.controls,
                    pointer: None,
                    now: Instant::now(),
                },
            )
            .unwrap();
        let pixels = self.canvas.data().as_chunks::<4>().0;
        if damage.full || damage.regions.is_empty() {
            copy_rgb(&mut self.output, pixels);
        } else {
            copy_regions(
                &mut self.output,
                pixels,
                self.canvas.width() as usize,
                &damage.regions,
            );
        }
        black_box(&self.output);
    }

    fn drag(&mut self, name: &str, points: &[Point], batch: usize) {
        self.editor.press(points[0], 6.);
        self.frame();
        PATCH_ALLOCATIONS.set(0);
        let mut frames = Vec::new();
        let mut bounds = Vec::new();
        let viewport = IntRect::from_xywh(0, 0, self.canvas.width(), self.canvas.height()).unwrap();
        for group in points[1..].chunks(batch) {
            for &p in group {
                self.editor.motion(p);
            }
            let start = Instant::now();
            self.frame();
            frames.push(start.elapsed().as_nanos());
            if batch > 1 {
                let start = Instant::now();
                for _ in 0..64 {
                    black_box(
                        black_box(&self.editor)
                            .draft_bounds(Transform::identity(), viewport.to_rect()),
                    );
                }
                bounds.push(start.elapsed().as_nanos() / 64);
            }
        }
        frames.sort_unstable();
        bounds.sort_unstable();
        let p95 = (frames.len() * 95).div_ceil(100) - 1;
        println!(
            "{} {name}: {} frames p95={} us, bounds={:?} ns, patch allocations={}",
            self.canvas.width(),
            frames.len(),
            frames[p95] / 1000,
            bounds.get(p95),
            PATCH_ALLOCATIONS.get()
        );
        self.editor.release(*points.last().unwrap());
        self.frame();
    }

    fn caption(&mut self) {
        self.editor.apply(EditAction::Tool(Tool::Text));
        let p = Point::new(280., 170.);
        self.editor.press(p, 0.);
        self.editor.release(p);
        self.editor.insert_text("Йо\u{301} 42");
        self.frame();
        let before = self.preview.background.recovery_bytes;
        self.editor.finish();
        self.frame();
        let after = self.preview.background.recovery_bytes;
        self.editor.undo();
        self.frame();
        println!(
            "{} recovery bytes commit={} undo={}",
            self.canvas.width(),
            after - before,
            self.preview.background.recovery_bytes - after
        );
    }
}

#[test]
#[ignore = "release measurement of software composition and output buffer conversion"]
fn editor_frame_cost() {
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        let mut scene = Bench::new(w, h);
        let point = |x: f32, y: f32| Point::new(w as f32 * x, h as f32 * y);
        let line = |x: f32, y: f32, dx: f32, dy: f32| {
            (0..=120)
                .map(|i| {
                    let t = i as f32 / 120.;
                    point(x + dx * t, y + dy * t)
                })
                .collect::<Vec<_>>()
        };
        scene.drag("select", &line(0.05, 0.05, 0.75, 0.75), 1);
        scene.drag("resize", &line(0.8, 0.8, 0.08, 0.08), 1);
        scene.editor.apply(EditAction::Tool(Tool::Arrow));
        scene.editor.press(Point::new(200., 150.), 0.);
        scene.editor.release(Point::new(580., 260.));
        scene.frame();
        scene.caption();
        for tool in [Tool::Arrow, Tool::Box] {
            scene.editor.apply(EditAction::Tool(tool));
            scene.drag(&format!("{tool:?}"), &line(0.2, 0.23, 0.45, 0.32), 1);
        }
        scene.editor.apply(EditAction::Tool(Tool::Pen));
        let points: Vec<_> = (0..3600)
            .map(|i| {
                let t = i as f32 / 3599.;
                point(0.2 + t * 0.5, 0.5 + 0.13 * (t * 58.).sin())
            })
            .collect();
        scene.drag("pen", &points, 30);
    }
}
