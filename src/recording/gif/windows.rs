pub(crate) use crate::capture::RecordingRegion as Region;
use anyhow::Result;

impl Region {
    pub(super) fn size(&self) -> (u32, u32) {
        (self.width(), self.height())
    }
}
pub(super) fn open(
    region: Region,
    show_cursor: bool,
) -> Result<impl FnMut(&mut Vec<u8>) -> Result<bool>> {
    let mut source = region.open(show_cursor)?;
    Ok(move |pixels: &mut Vec<u8>| source.read_frame(pixels).map(|()| true))
}
