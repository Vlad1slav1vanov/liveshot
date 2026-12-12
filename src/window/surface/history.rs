use tiny_skia::IntRect;

#[derive(Clone, Copy)]
pub(in crate::window) enum FrameUpdate<'a> {
    Full(&'static str),
    Partial(&'a [IntRect]),
}

impl<'a> FrameUpdate<'a> {
    pub(super) fn repair_regions(
        self,
        age: u8,
        previous: Option<&'a [IntRect]>,
    ) -> Result<(&'a [IntRect], &'a [IntRect]), &'static str> {
        match self {
            Self::Full(reason) => Err(reason),
            Self::Partial([]) => Err("empty_damage"),
            Self::Partial(current) if age == 1 => Ok((current, &[])),
            Self::Partial(current) if age == 2 => previous
                .map(|previous| (current, previous))
                .ok_or("unknown_buffer_history"),
            Self::Partial(_) => Err("buffer_age"),
        }
    }
}

#[derive(Default)]
pub(in crate::window) struct OutputHistory {
    pub(super) previous: Option<Vec<IntRect>>,
}

impl OutputHistory {
    pub(super) fn record(&mut self, update: FrameUpdate<'_>, presented: bool) {
        if let (FrameUpdate::Partial(regions), true) = (update, presented) {
            let previous = self.previous.get_or_insert_with(Vec::new);
            previous.clear();
            previous.extend_from_slice(regions);
        } else {
            self.previous = None;
        }
    }
}
