use super::*;
use std::path::PathBuf;

fn open_reader(api: &MediaFoundation, path: &Path) -> Result<IMFSourceReader> {
    type OpenReader = unsafe extern "system" fn(*const u16, Object, *mut Object) -> HRESULT;
    let open: OpenReader = unsafe { *api._read_write.get(b"MFCreateSourceReaderFromURL\0")? };
    let url: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    object(|out| unsafe { open(url.as_ptr(), ptr::null_mut(), out) })
}

pub(in crate::recording::mp4) fn effects(path: &Path) -> Result<()> {
    let api = MediaFoundation::open()?;
    let reader = open_reader(&api, path)?;
    let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    unsafe {
        let native = reader.GetNativeMediaType(video, 0)?;
        ensure!(native.GetUINT64(&MF_MT_FRAME_SIZE)? == (602u64 << 32 | 402));
        reader.SetCurrentMediaType(
            video,
            None,
            &api.media_type(&MFMediaType_Video, &MFVideoFormat_NV12)?,
        )?;
    }
    let mut frame = 0;
    read_samples(&reader, video, |pts, bytes| {
        ensure!((pts - frame * SECOND / 30).abs() < SECOND / 500);
        // Both probes are on the first luma row, independent of native pitch.
        ensure!(bytes.len() >= 602);
        for y in &bytes[600..602] {
            ensure!((*y > 45) != (6..25).contains(&frame));
        }
        let ring = bytes[205..231].iter().any(|&y| y > 30);
        ensure!(ring == ((10..20).contains(&frame) || frame == 29));
        frame += 1;
        Ok(())
    })?;
    ensure!(frame == 30);
    Ok(())
}

pub(in crate::recording::mp4) fn controls(clips: &[PathBuf; 2]) -> Result<()> {
    verify(clips, false)
}

pub(in crate::recording::mp4) fn motion(clips: &[PathBuf]) -> Result<()> {
    ensure!(clips.len() == 8);
    verify(clips, true)
}

fn verify(clips: &[PathBuf], motion: bool) -> Result<()> {
    let api = MediaFoundation::open()?;
    for (index, path) in clips.iter().enumerate() {
        let sound = motion || index == 1;
        let (width, height) = match (motion, index) {
            (false, _) => (128u64, 96u64),
            (true, 0..4) => (1920, 1080),
            (true, _) => (3840, 2160),
        };
        let reader = open_reader(&api, path)?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        unsafe {
            let native = reader.GetNativeMediaType(video, 0)?;
            ensure!(
                native.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_H264,
                "Expected H.264"
            );
            ensure!(
                native.GetUINT64(&MF_MT_FRAME_SIZE)? == (width << 32 | height),
                "Unexpected dimensions"
            );
            ensure!(
                reader.GetNativeMediaType(1 + u32::from(sound), 0).is_err(),
                "Unexpected extra track"
            );
            let track = reader.GetNativeMediaType(audio, 0);
            if sound {
                ensure!(
                    track?.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_AAC,
                    "Expected AAC"
                );
                reader.SetCurrentMediaType(audio, None, &api.audio_type(&MFAudioFormat_PCM)?)?;
            } else {
                ensure!(track.is_err(), "Unexpected audio");
            }
            reader.SetCurrentMediaType(
                video,
                None,
                &api.media_type(&MFMediaType_Video, &MFVideoFormat_NV12)?,
            )?;
        }
        let mut frame = 0;
        read_samples(&reader, video, |pts, bytes| {
            ensure!(
                (pts - frame * SECOND / 30).abs() < SECOND / 500,
                "Unexpected video timestamp"
            );
            if !motion {
                // Studio-range BT.709 luma is 60 for the red fixture and 31 for the blue one.
                let expected = if frame < 15 { 60 } else { 31 };
                ensure!(
                    i16::from(bytes[0]).abs_diff(expected) < 10,
                    "Wrong decoded frame color"
                );
            }
            frame += 1;
            Ok(())
        })?;
        ensure!(frame == 30, "Incomplete video");
        if sound {
            let mut last_pts = None;
            let mut count = 0;
            let mut peak = 0;
            read_samples(&reader, audio, |pts, bytes| {
                ensure!(
                    last_pts.is_none_or(|last| pts >= last),
                    "Unexpected audio timestamp"
                );
                last_pts = Some(pts);
                count += bytes.len() / 4;
                for sample in bytes.as_chunks::<2>().0 {
                    peak = peak.max(i16::from_le_bytes(*sample).unsigned_abs());
                }
                Ok(())
            })?;
            // Allow up to two AAC packets of encoder delay or terminal padding.
            ensure!(
                count.abs_diff(RATE as usize) <= 2048 && peak > 8000,
                "Missing control tone"
            );
        }
    }
    Ok(())
}

pub(in crate::recording::mp4) fn decoded_audio(path: &Path) -> Result<Option<Vec<[i16; 2]>>> {
    let api = MediaFoundation::open()?;
    let reader = open_reader(&api, path)?;
    let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    unsafe {
        if let Ok(track) = reader.GetNativeMediaType(audio, 0) {
            ensure!(track.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_AAC);
            ensure!(reader.GetNativeMediaType(2, 0).is_err());
            reader.SetCurrentMediaType(audio, None, &api.audio_type(&MFAudioFormat_PCM)?)?;
        } else {
            ensure!(reader.GetNativeMediaType(1, 0).is_err());
            return Ok(None);
        }
    }
    let mut pcm = Vec::new();
    read_samples(&reader, audio, |_, bytes| {
        let (frames, remainder) = bytes.as_chunks::<4>();
        ensure!(remainder.is_empty());
        pcm.extend(
            frames
                .iter()
                .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])]),
        );
        Ok(())
    })?;
    Ok(Some(pcm))
}

pub(in crate::recording::mp4) fn video_flashes(path: &Path) -> Result<Vec<i64>> {
    let api = MediaFoundation::open()?;
    let reader = open_reader(&api, path)?;
    let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    unsafe {
        reader.SetCurrentMediaType(
            video,
            None,
            &api.media_type(&MFMediaType_Video, &MFVideoFormat_NV12)?,
        )?;
    }
    let mut flashes = Vec::new();
    let mut bright = false;
    read_samples(&reader, video, |pts, bytes| {
        let next = bytes[0] > 170;
        if next && !bright {
            flashes.push(pts);
        }
        bright = next;
        Ok(())
    })?;
    Ok(flashes)
}

fn read_samples(
    reader: &IMFSourceReader,
    stream: u32,
    mut inspect: impl FnMut(i64, &[u8]) -> Result<()>,
) -> Result<()> {
    loop {
        let (mut flags, mut pts, mut sample) = (0, 0, None);
        unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut pts),
                Some(&mut sample),
            )?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut length) = (ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut length))?;
                let result = if data.is_null() || length == 0 {
                    Err(anyhow::anyhow!("Empty decoded sample"))
                } else {
                    inspect(pts, slice::from_raw_parts(data, length as usize))
                };
                buffer.Unlock()?;
                result?;
            }
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(());
        }
    }
}
