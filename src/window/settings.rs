use super::{
    Action, WindowUi,
    widgets::{ACCENT, INK},
};
use crate::model::Command;
use anyhow::Result;
use tiny_skia::Color;

impl WindowUi {
    pub fn present_settings(
        &mut self,
        path: &str,
        keys: &[String; 2],
        recording: Option<(usize, &str)>,
        notice: &str,
    ) -> Result<()> {
        self.prepare()?;

        self.canvas.fill(Color::from_rgba8(247, 248, 249, 255));
        self.label(20., 14., "Liveshot", 24., INK);

        self.label(20., 65., "Папка снимков", 15., INK);
        self.label(20., 89., path, 14., INK);
        self.button([20., 114., 115., 30.], "Выбрать…", Action::Folder, ACCENT);

        for (i, key) in keys.iter().enumerate() {
            let y = 165. + i as f32 * 42.;
            self.label(20., y + 5., ["Область", "Весь экран"][i], 15., INK);
            self.button(
                [165., y, 335., 32.],
                recording
                    .filter(|&(index, _)| index == i)
                    .map_or(key.as_str(), |(_, label)| label),
                Action::Key(i),
                ACCENT,
            );
        }

        self.button(
            [20., 261., 134., 34.],
            "Снять область",
            Action::Command(Command::Area),
            INK,
        );
        self.button(
            [162., 261., 150., 34.],
            "Снять весь экран",
            Action::Command(Command::Full),
            INK,
        );
        self.button(
            [320., 261., 80., 34.],
            "Выход",
            Action::Command(Command::Quit),
            INK,
        );

        self.label(20., 313., notice, 13., INK);

        self.present()
    }
}
