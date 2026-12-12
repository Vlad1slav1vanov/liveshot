use super::*;
use std::path::PathBuf;

pub(in crate::recording::mp4) fn controls(clips: &[PathBuf; 2]) -> Result<()> {
    let api = MediaFoundation::open()?;
    type OpenReader = unsafe extern "system" fn(*const u16, Object, *mut Object) -> HRESULT;
    let open: OpenReader = unsafe { *api._read_write.get(b"MFCreateSourceReaderFromURL\0")? };
    for (index, path) in clips.iter().enumerate() {
        let sound = index == 1;
        let url: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let reader: IMFSourceReader =
            object(|out| unsafe { open(url.as_ptr(), ptr::null_mut(), out) })?;
        let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        unsafe {
            let native = reader.GetNativeMediaType(video, 0)?;
            ensure!(
                native.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_H264,
                "Expected H.264"
            );
            ensure!(
                native.GetUINT64(&MF_MT_FRAME_SIZE)? == (128u64 << 32 | 96),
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
            // Studio-range BT.709 luma is 60 for the red fixture and 31 for the blue one.
            let expected = if frame < 15 { 60 } else { 31 };
            ensure!(
                i16::from(bytes[0]).abs_diff(expected) < 10,
                "Wrong decoded frame color"
            );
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
