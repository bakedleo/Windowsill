//! Has Windows decode video. Its part for that is loaded only when it is needed: some editions of Windows come
//! without it.

use windows::core::{s, w, Result, GUID, HRESULT};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windowsill::core::film::{Codec, Film, Shot, Tone};
use windowsill::core::wav::Format;

/// The functions of mfplat.dll that are needed here.
struct Mf {
    media_type: unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT,
    sample: unsafe extern "system" fn(*mut Option<IMFSample>) -> HRESULT,
    buffer: unsafe extern "system" fn(u32, *mut Option<IMFMediaBuffer>) -> HRESULT,
    #[allow(clippy::type_complexity)]
    list: unsafe extern "system" fn(GUID, i32, *const MFT_REGISTER_TYPE_INFO, *const MFT_REGISTER_TYPE_INFO, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT,
}

impl Mf {
    /// For the thread that decodes. (Started once and never shut down: that is what the end of the program does.)
    fn load() -> Result<Mf> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let dll = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let find = |name| GetProcAddress(dll, name).ok_or_else(windows::core::Error::from_win32);
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT = std::mem::transmute(find(s!("MFStartup"))?);
            // (without its network parts)
            start(MF_VERSION, MFSTARTUP_LITE).ok()?;
            Ok(Mf {
                media_type: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(s!("MFCreateMediaType"))?),
                sample: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(s!("MFCreateSample"))?),
                buffer: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(s!("MFCreateMemoryBuffer"))?),
                list: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(find(s!("MFTEnumEx"))?),
            })
        }
    }

    /// The first program that takes this kind of thing.
    fn find(&self, category: GUID, kind: GUID, subtype: GUID) -> Result<IMFTransform> {
        unsafe {
            let wanted = MFT_REGISTER_TYPE_INFO { guidMajorType: kind, guidSubtype: subtype };
            let (mut all, mut n) = (std::ptr::null_mut(), 0);
            let flags = MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_LOCALMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0;
            (self.list)(category, flags, &wanted, std::ptr::null(), &mut all, &mut n).ok()?;
            let mut found = None;
            for i in 0..n as usize {
                // (each is taken out of the list, so that it is released)
                if let Some(a) = (*all.add(i)).take() {
                    found = found.or_else(|| a.ActivateObject::<IMFTransform>().ok());
                }
            }
            CoTaskMemFree(Some(all as *const _));
            found.ok_or(E_NOTIMPL.into())
        }
    }

    fn new_type(&self, kind: GUID, subtype: GUID) -> Result<IMFMediaType> {
        unsafe {
            let mut t = None;
            (self.media_type)(&mut t).ok()?;
            let t = t.ok_or(E_FAIL)?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &kind)?;
            t.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            Ok(t)
        }
    }

    fn new_sample(&self, data: Option<&[u8]>, size: u32) -> Result<IMFSample> {
        unsafe {
            let (mut sample, mut buffer) = (None, None);
            (self.sample)(&mut sample).ok()?;
            (self.buffer)(size, &mut buffer).ok()?;
            let (sample, buffer) = (sample.ok_or(E_FAIL)?, buffer.ok_or(E_FAIL)?);
            if let Some(data) = data {
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None)?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len().min(size as usize));
                buffer.Unlock()?;
                buffer.SetCurrentLength(data.len() as u32)?;
            }
            sample.AddBuffer(&buffer)?;
            Ok(sample)
        }
    }
}

/// A decoded picture: a plane of brightness, and one of a quarter the size with two colours for each pixel.
pub struct Nv12<'a> {
    pub data: &'a [u8],
    pub stride: usize,
    /// Rows of the first plane, which may be more than can be seen.
    pub rows: usize,
    pub width: usize,
    pub height: usize,
    pub full_range: bool,
}

pub struct Decoder {
    mf: Mf,
    it: IMFTransform,
    size: (u32, u32),
    stride: usize,
    rows: usize,
    full_range: bool,
    /// The decoder brings the memory itself.
    gives: bool,
    need: u32,
}

impl Decoder {
    pub fn new(film: &Film) -> Result<Decoder> {
        let mf = Mf::load()?;
        unsafe {
            let subtype = match film.codec {
                Codec::H264 => MFVideoFormat_H264,
                Codec::H265 => MFVideoFormat_HEVC,
            };
            // (H.265 is an extension from the Store)
            let it = mf.find(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, subtype)?;
            let kind = mf.new_type(MFMediaType_Video, subtype)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, (film.width as u64) << 32 | film.height as u64)?;
            it.SetInputType(0, &kind, 0)?;
            let mut d = Decoder { mf, it, size: (film.width, film.height), stride: 0, rows: 0, full_range: false, gives: false, need: 0 };
            d.output()?;
            d.it.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            d.it.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(d)
        }
    }

    /// Agrees on what comes out: at the start, and when the video turns out to be another one than it said.
    fn output(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let kind = self.it.GetOutputAvailableType(0, i)?;
                if kind.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.it.SetOutputType(0, &kind, 0)?;
                let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (w, h) = ((size >> 32) as usize, size as u32 as usize);
                self.stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).ok().filter(|s| *s > 0).map_or(w, |s| s as usize);
                self.rows = h;
                self.full_range = kind.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
                let info = self.it.GetOutputStreamInfo(0)?;
                self.gives = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
                self.need = info.cbSize.max((self.stride * h * 3 / 2) as u32);
                return Ok(());
            }
            Err(E_FAIL.into())
        }
    }

    /// Decodes one picture. `show` gets what comes out, which may be an earlier one.
    pub fn decode(&mut self, shot: &Shot, mut show: impl FnMut(Nv12)) -> Result<()> {
        unsafe {
            let sample = self.mf.new_sample(Some(&shot.data), shot.data.len() as u32)?;
            sample.SetSampleTime((shot.at * 10_000.0) as i64)?;
            if let Err(e) = self.it.ProcessInput(0, &sample, 0) {
                if e.code() != MF_E_NOTACCEPTING {
                    return Err(e);
                }
                self.take(&mut show)?;
                self.it.ProcessInput(0, &sample, 0)?;
            }
            self.take(&mut show)
        }
    }

    fn take(&mut self, show: &mut impl FnMut(Nv12)) -> Result<()> {
        unsafe {
            // (each turn takes a picture out or changes the type; more than a few in a row do not happen)
            for _ in 0..64 {
                let own = if self.gives { None } else { Some(self.mf.new_sample(None, self.need)?) };
                let mut out = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: std::mem::ManuallyDrop::new(own), dwStatus: 0, pEvents: std::mem::ManuallyDrop::new(None) }];
                let mut status = 0;
                let done = self.it.ProcessOutput(0, &mut out, &mut status);
                let [out] = out;
                let sample = std::mem::ManuallyDrop::into_inner(out.pSample);
                drop(std::mem::ManuallyDrop::into_inner(out.pEvents));
                match done {
                    Ok(()) => {
                        if let Some(sample) = sample {
                            self.shown(&sample, show)?;
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.output()?,
                    Err(e) => return Err(e),
                }
            }
            Err(E_FAIL.into())
        }
    }

    fn shown(&self, sample: &IMFSample, show: &mut impl FnMut(Nv12)) -> Result<()> {
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut at, None, Some(&mut len))?;
            let (width, height) = (self.size.0 as usize, self.size.1 as usize);
            let (stride, rows) = (self.stride, self.rows);
            if len as usize >= stride * rows * 3 / 2 && stride > 0 {
                let data = std::slice::from_raw_parts(at, len as usize);
                show(Nv12 { data, stride, rows, width: width.min(stride), height: height.min(rows), full_range: self.full_range });
            }
            buffer.Unlock()
        }
    }
}

/// Turns AAC into plain sound of 16 bits.
pub struct Ear {
    mf: Mf,
    it: IMFTransform,
    pub format: Format,
    need: u32,
}

impl Ear {
    pub fn new(tone: &Tone) -> Result<Ear> {
        let mf = Mf::load()?;
        unsafe {
            let it = mf.find(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_AAC)?;
            let kind = mf.new_type(MFMediaType_Audio, MFAudioFormat_AAC)?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, tone.rate)?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, tone.channels as u32)?;
            kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            // (what follows a WAVEFORMATEX in a HEAACWAVEFORMAT: plain AAC, and no profile given)
            let mut more = vec![0u8, 0, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            more.extend(&tone.config);
            kind.SetBlob(&MF_MT_USER_DATA, &more)?;
            it.SetInputType(0, &kind, 0)?;
            let mut e = Ear { mf, it, format: Format { channels: tone.channels, rate: tone.rate }, need: 0 };
            e.output()?;
            e.it.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            e.it.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(e)
        }
    }

    fn output(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let kind = self.it.GetOutputAvailableType(0, i)?;
                let (channels, bits) = (kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?, kind.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)?);
                if kind.GetGUID(&MF_MT_SUBTYPE)? != MFAudioFormat_PCM || bits != 16 || channels > 2 {
                    continue;
                }
                self.it.SetOutputType(0, &kind, 0)?;
                self.format = Format { channels: channels as u16, rate: kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? };
                self.need = self.it.GetOutputStreamInfo(0)?.cbSize.max(65_536);
                return Ok(());
            }
            Err(E_FAIL.into())
        }
    }

    /// What there is to hear of a moment (or of the one before it). Its `format` may change with it.
    pub fn decode(&mut self, moment: &Shot) -> Result<Vec<u8>> {
        let mut out = vec![];
        unsafe {
            let sample = self.mf.new_sample(Some(&moment.data), moment.data.len() as u32)?;
            sample.SetSampleTime((moment.at * 10_000.0) as i64)?;
            self.it.ProcessInput(0, &sample, 0)?;
            for _ in 0..64 {
                let own = Some(self.mf.new_sample(None, self.need)?);
                let mut to = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: std::mem::ManuallyDrop::new(own), dwStatus: 0, pEvents: std::mem::ManuallyDrop::new(None) }];
                let mut status = 0;
                let done = self.it.ProcessOutput(0, &mut to, &mut status);
                let [to] = to;
                let sample = std::mem::ManuallyDrop::into_inner(to.pSample);
                drop(std::mem::ManuallyDrop::into_inner(to.pEvents));
                match done {
                    Ok(()) => {
                        let buffer = sample.ok_or(E_FAIL)?.ConvertToContiguousBuffer()?;
                        let (mut at, mut len) = (std::ptr::null_mut(), 0);
                        buffer.Lock(&mut at, None, Some(&mut len))?;
                        if !at.is_null() {
                            out.extend_from_slice(std::slice::from_raw_parts(at, len as usize));
                        }
                        buffer.Unlock()?;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        out.clear();
                        self.output()?;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(out)
    }
}
