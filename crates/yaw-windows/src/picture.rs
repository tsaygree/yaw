//! WIC container probes and PNG thumbnails, with no persistent COM objects or output files.
use crate::{com::Apartment, failure::from_hresult, folder::has_nul};
use std::path::Path;
use windows::Win32::Foundation::{GENERIC_READ, HGLOBAL};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{
    CreateStreamOnHGlobal, IPropertyBag2, PROPVARIANT, PropVariantClear,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::System::Variant::VT_UI2;
use windows::core::{GUID, HSTRING, Interface, w};
use yaw_core::interfaces::{Failure, FailureCause, PictureFormat};

fn unsupported() -> Failure {
    Failure::lasting(FailureCause::Unsupported)
}
fn map(error: windows::core::Error) -> Failure {
    from_hresult(error.code())
}
fn validate_path(path: &Path) -> Result<(), Failure> {
    if has_nul(path) {
        Err(Failure::lasting(FailureCause::NotFound))
    } else {
        Ok(())
    }
}
pub(crate) fn factory() -> Result<IWICImagingFactory, Failure> {
    // The caller holds its apartment guard for this factory's entire lifetime.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.map_err(map)
}
fn container(guid: GUID) -> PictureFormat {
    [
        (GUID_ContainerFormatJpeg, PictureFormat::Jpeg),
        (GUID_ContainerFormatPng, PictureFormat::Png),
        (GUID_ContainerFormatBmp, PictureFormat::Bmp),
        (GUID_ContainerFormatGif, PictureFormat::Gif),
        (GUID_ContainerFormatTiff, PictureFormat::Tiff),
        (GUID_ContainerFormatWebp, PictureFormat::Webp),
        (GUID_ContainerFormatWmp, PictureFormat::JpegXr),
    ]
    .into_iter()
    .find_map(|(known, format)| (guid == known).then_some(format))
    .unwrap_or(PictureFormat::Other)
}
fn probe(
    factory: &IWICImagingFactory,
    path: &Path,
) -> Result<(PictureFormat, IWICBitmapFrameDecode, u32, u32), Failure> {
    // Lossless UTF-16 filename; NUL validation precedes all OS calls in public entry points.
    unsafe {
        let decoder = factory
            .CreateDecoderFromFilename(
                &HSTRING::from(path.as_os_str()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(map)?;
        let format = container(decoder.GetContainerFormat().map_err(map)?);
        let frame = decoder.GetFrame(0).map_err(map)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).map_err(map)?;
        if width == 0 || height == 0 {
            return Err(unsupported());
        }
        Ok((format, frame, width, height))
    }
}

/// Probe only the container header and frame-0 size; no pixel decoding or application guarantee.
pub fn format(path: &Path) -> Result<PictureFormat, Failure> {
    validate_path(path)?;
    let _apartment = Apartment::enter()?;
    let factory = factory()?;
    let (format, _frame, _, _) = probe(&factory, path)?;
    Ok(format)
}

fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> Result<(u32, u32), Failure> {
    if width <= max_width && height <= max_height {
        return Ok((width, height));
    }
    let horizontal = u64::from(max_width)
        .checked_mul(u64::from(height))
        .ok_or_else(unsupported)?;
    let vertical = u64::from(max_height)
        .checked_mul(u64::from(width))
        .ok_or_else(unsupported)?;
    let rounded = |side: u32, limit: u32, divisor: u32| -> Result<u32, Failure> {
        let product = u64::from(side)
            .checked_mul(u64::from(limit))
            .ok_or_else(unsupported)?;
        let value = product
            .checked_add(u64::from(divisor) / 2)
            .ok_or_else(unsupported)?
            / u64::from(divisor);
        u32::try_from(value.max(1)).map_err(|_| unsupported())
    };
    if horizontal <= vertical {
        Ok((max_width, rounded(height, max_width, width)?))
    } else {
        Ok((rounded(width, max_height, height)?, max_height))
    }
}

/// Frame 0's EXIF orientation as WIC reports it; 1 (as stored) when it is missing or not valid.
fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    // The value is written by WIC, read according to its type tag and cleared before it goes out of scope.
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else {
            return 1;
        };
        let mut value = PROPVARIANT::default();
        if reader
            .GetMetadataByName(w!("System.Photo.Orientation"), &mut value)
            .is_err()
        {
            return 1;
        }
        let tagged = &value.Anonymous.Anonymous;
        let orientation = if tagged.vt == VT_UI2 && (1..=8).contains(&tagged.Anonymous.uiVal) {
            tagged.Anonymous.uiVal
        } else {
            1
        };
        let _ = PropVariantClear(&mut value);
        orientation
    }
}

/// The WIC transform of an EXIF orientation and whether it swaps the sides; none for "as stored".
fn turn(orientation: u16) -> Option<(WICBitmapTransformOptions, bool)> {
    let both =
        |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
    match orientation {
        2 => Some((WICBitmapTransformFlipHorizontal, false)),
        3 => Some((WICBitmapTransformRotate180, false)),
        4 => Some((WICBitmapTransformFlipVertical, false)),
        5 => Some((
            both(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal),
            true,
        )),
        6 => Some((WICBitmapTransformRotate90, true)),
        7 => Some((
            both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
            true,
        )),
        8 => Some((WICBitmapTransformRotate270, true)),
        _ => None,
    }
}

/// Decode frame 0, turn it the way its EXIF orientation says (as WIC reports it, like the desktop), fit
/// the displayed size without upscaling, and encode a PNG entirely in memory.
pub fn thumbnail(path: &Path, max_width: u32, max_height: u32) -> Result<Vec<u8>, Failure> {
    validate_path(path)?;
    if max_width == 0 || max_height == 0 {
        return Err(unsupported());
    }
    let _apartment = Apartment::enter()?;
    let factory = factory()?;
    let (format, frame, width, height) = probe(&factory, path)?;
    if format == PictureFormat::Other {
        return Err(unsupported());
    }
    let turn = turn(orientation(&frame));
    let swap = turn.is_some_and(|(_, swap)| swap);
    let (shown_width, shown_height) = if swap { (height, width) } else { (width, height) };
    let (output_width, output_height) = fit(shown_width, shown_height, max_width, max_height)?;
    let (scaled_width, scaled_height) = if swap {
        (output_height, output_width)
    } else {
        (output_width, output_height)
    };
    let stride = output_width.checked_mul(4).ok_or_else(unsupported)?;
    let size = stride.checked_mul(output_height).ok_or_else(unsupported)?;
    let size = usize::try_from(size).map_err(|_| unsupported())?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(size).map_err(|_| unsupported())?;
    pixels.resize(size, 0);
    // All interfaces are scoped after the apartment guard. WIC owns conversion and encoding.
    unsafe {
        let source: IWICBitmapSource = if (width, height) == (scaled_width, scaled_height) {
            frame.cast().map_err(map)?
        } else {
            let scaler = factory.CreateBitmapScaler().map_err(map)?;
            scaler
                .Initialize(
                    &frame,
                    scaled_width,
                    scaled_height,
                    WICBitmapInterpolationModeFant,
                )
                .map_err(map)?;
            scaler.cast().map_err(map)?
        };
        let converter = factory.CreateFormatConverter().map_err(map)?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(map)?;
        if let Some((options, _)) = turn {
            let bitmap = factory
                .CreateBitmapFromSource(&converter, WICBitmapCacheOnLoad)
                .map_err(map)?;
            let rotator = factory.CreateBitmapFlipRotator().map_err(map)?;
            rotator.Initialize(&bitmap, options).map_err(map)?;
            let (mut turned_width, mut turned_height) = (0, 0);
            rotator
                .GetSize(&mut turned_width, &mut turned_height)
                .map_err(map)?;
            if (turned_width, turned_height) != (output_width, output_height) {
                return Err(unsupported());
            }
            rotator
                .CopyPixels(std::ptr::null(), stride, &mut pixels)
                .map_err(map)?;
        } else {
            converter
                .CopyPixels(std::ptr::null(), stride, &mut pixels)
                .map_err(map)?;
        }
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(map)?;
        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .map_err(map)?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(map)?;
        let mut encoded: Option<IWICBitmapFrameEncode> = None;
        let mut options: Option<IPropertyBag2> = None;
        encoder.CreateNewFrame(&mut encoded, &mut options).map_err(map)?;
        let encoded = encoded.ok_or_else(unsupported)?;
        encoded.Initialize(options.as_ref()).map_err(map)?;
        encoded.SetSize(output_width, output_height).map_err(map)?;
        let mut pixel_format = GUID_WICPixelFormat32bppBGRA;
        encoded.SetPixelFormat(&mut pixel_format).map_err(map)?;
        if pixel_format != GUID_WICPixelFormat32bppBGRA {
            return Err(unsupported());
        }
        encoded.WritePixels(output_height, stride, &pixels).map_err(map)?;
        encoded.Commit().map_err(map)?;
        encoder.Commit().map_err(map)?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).map_err(map)?;
        let length = u32::try_from(stat.cbSize).map_err(|_| unsupported())?;
        let length_usize = usize::try_from(length).map_err(|_| unsupported())?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length_usize).map_err(|_| unsupported())?;
        bytes.resize(length_usize, 0);
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(map)?;
        let mut read = 0;
        let result = stream.Read(bytes.as_mut_ptr().cast(), length, Some(&mut read));
        result.ok().map_err(map)?;
        if read != length || length == 0 {
            return Err(Failure::short_lived(FailureCause::Other));
        }
        Ok(bytes)
    }
}
