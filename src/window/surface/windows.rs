use super::*;

impl WindowUi {
    pub(crate) fn verify_native_repaint(&mut self, editor: &crate::editor::Editor) -> Result<()> {
        use anyhow::ensure;
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::InvalidateRect};

        let handle = hwnd(&self.window).context("Missing test window handle")?;
        {
            let mut buffer = self
                .surface
                .buffer_mut()
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            ensure!(buffer.age() == 1, "Expected the previous Win32 surface");
            buffer[0] = 0x00123456;
        }
        let rect = RECT {
            right: 1,
            bottom: 1,
            ..RECT::default()
        };
        ensure!(
            unsafe { InvalidateRect(handle, &rect, 0) } != 0,
            "InvalidateRect"
        );
        ensure!(
            needs_window_repaint(&self.window),
            "Expected a native update region"
        );
        self.present_editor(editor, "")?;
        self.verify_native_buffer()
    }

    pub(crate) fn verify_native_replacement_buffer(
        &mut self,
        editor: &crate::editor::Editor,
    ) -> Result<()> {
        let context =
            SurfaceContext::new(self.window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.surface =
            Surface::new(&context, self.window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.present_editor(editor, "")?;
        self.verify_native_buffer()
    }

    fn verify_native_buffer(&mut self) -> Result<()> {
        let buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        anyhow::ensure!(
            buffer
                .iter()
                .zip(self.canvas.data().as_chunks::<4>().0)
                .all(|(&actual, &[r, g, b, _])| actual == u32::from_be_bytes([0, r, g, b])),
            "Native buffer disagrees with the complete preview"
        );
        Ok(())
    }
}
