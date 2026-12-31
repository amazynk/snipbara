use super::*;
use crate::{errors::Fill, note, portal::screen::share};
use anyhow::{Context, ensure};
use pipewire::{self as pw, spa};
use spa::buffer::{
    ChunkFlags,
    meta::{MetaBitmap, MetaCursor, MetaHeader, MetaHeaderFlags},
};

/// Every source sends a picture right away. A minimized window never does.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// What was on the screen in an area, without the pointer.
pub(crate) struct Surface(Frame);

impl Surface {
    pub(super) fn new(w: u32, h: u32, pixels: Vec<u8>) -> Self {
        Self(Frame {
            w,
            h,
            translucent: false,
            pixels: Arc::new(pixels),
        })
    }

    #[expect(clippy::unnecessary_wraps, reason = "On a Mac this can fail")]
    pub(crate) fn with_pixels<T>(&self, read: impl FnOnce(&[u8], usize, Area) -> T) -> Result<T> {
        let Self(frame) = self;
        Ok(read(&frame.pixels, frame.w as usize * 4, frame.rect()))
    }
}

pub(super) fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("WAYLAND_SOCKET").is_some()
}

pub(super) fn run(feed: Arc<Feed>, target: Display, fps: u32) -> Result<()> {
    if !wayland() {
        return x11(&feed, target, fps);
    }
    let shared = match &feed.again {
        Some(shared) => shared.clone(),
        None => match share(&feed.wish, || feed.done())? {
            Some(shared) => Arc::new(shared),
            None => return Ok(()),
        },
    };
    feed.kept.fill(shared.kept.clone());
    feed.place.fill(shared.place);
    feed.window.store(shared.window, Ordering::Release);
    feed.shared.fill(Arc::downgrade(&shared));
    // The stream begins with the screen as it is then.
    feed.clear(shared.asked);
    pipewire(&feed, &shared, fps)
}

/// What each picture should bring along: the pointer, and whether the picture
/// itself is any good.
fn extras() -> Result<[Vec<u8>; 2]> {
    use spa::{
        param::ParamType,
        pod::{ChoiceValue, Object, Property, Value, serialize::PodSerializer},
        sys,
        utils::{Choice, ChoiceEnum, ChoiceFlags, Id, SpaTypes},
    };
    let beside = |kind: u32, size: Value| {
        let object = Object {
            type_: SpaTypes::ObjectParamMeta.as_raw(),
            id: ParamType::Meta.as_raw(),
            properties: vec![
                Property::new(sys::SPA_PARAM_META_type, Value::Id(Id(kind))),
                Property::new(sys::SPA_PARAM_META_size, size),
            ],
        };
        let bytes = std::io::Cursor::new(vec![]);
        let done = PodSerializer::serialize(bytes, &Value::Object(object))?;
        anyhow::Ok(done.0.into_inner())
    };
    let room = |side: usize| {
        let bytes =
            size_of::<sys::spa_meta_cursor>() + size_of::<sys::spa_meta_bitmap>() + side * side * 4;
        bytes as i32
    };
    let range = ChoiceEnum::Range {
        default: room(256),
        min: room(1),
        max: room(1024),
    };
    let cursor = Value::Choice(ChoiceValue::Int(Choice(ChoiceFlags::empty(), range)));
    let header = Value::Int(size_of::<sys::spa_meta_header>() as i32);
    Ok([
        beside(sys::SPA_META_Cursor, cursor)?,
        beside(sys::SPA_META_Header, header)?,
    ])
}

/// What the pointer looks like now.
fn image(meta: &MetaCursor, shape: &MetaBitmap) -> Option<cursor::Image> {
    use spa::param::video::VideoFormat;
    let red_first = match shape.format() {
        VideoFormat::RGBA => true,
        VideoFormat::BGRA => false,
        other => {
            note!("A pointer in {other:?}");
            return None;
        }
    };
    let (size, hot) = (shape.size(), meta.hotspot());
    cursor::Image::new(
        (size.width, size.height),
        (hot.x, hot.y),
        shape.stride().unsigned_abs() as usize,
        red_first,
        shape.bitmap_data()?,
    )
}

fn pipewire(feed: &Arc<Feed>, shared: &Shared, fps: u32) -> Result<()> {
    use pw::properties::properties;
    use spa::{
        param::{
            format::{FormatProperties, MediaSubtype, MediaType},
            video::{VideoFormat, VideoInfoRaw},
        },
        pod::{self, Pod},
        utils::{Direction, Fraction, SpaTypes},
    };
    pw::init();
    let event_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&event_loop, None)?;
    let core = context.connect_fd_rc(shared.remote()?, None)?;
    let stream = pw::stream::StreamBox::new(
        &core,
        "Snipbara",
        properties! { *pw::keys::MEDIA_TYPE=>"Video",*pw::keys::MEDIA_CATEGORY=>"Capture",*pw::keys::MEDIA_ROLE=>"Screen" },
    )?;
    let receive = feed.clone();
    let status = feed.clone();
    let _listener = stream
        .add_local_listener_with_user_data(VideoInfoRaw::default())
        .state_changed(move |_, _, old, new| {
            use pw::stream::StreamState;
            note!("Screen: {old:?}, now {new:?}");
            if let StreamState::Error(e) = new {
                status.fail(e);
            } else if matches!(new, StreamState::Unconnected)
                && !matches!(old, StreamState::Unconnected)
            {
                status.fail(super::ENDED);
            }
        })
        .param_changed(|stream, info, id, param| {
            if id == spa::param::ParamType::Format.as_raw()
                && let Some(p) = param
            {
                // Without a size nothing arrives, and the capture says so.
                drop(info.parse(p));
                let size = info.size();
                note!(
                    "Screen: {} × {} pixels, {:?}",
                    size.width,
                    size.height,
                    info.format()
                );
                // Without them the pointer is missing, and nothing else.
                if let Err(e) = extras().and_then(|extras| {
                    let mut extras: Vec<_> =
                        extras.iter().filter_map(|e| Pod::from_bytes(e)).collect();
                    Ok(stream.update_params(&mut extras)?)
                }) {
                    note!("The screen comes without a pointer: {e:#}");
                }
            }
        })
        .process(move |stream, info| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            // Each picture says where the pointer is now.
            let pointed = buffer.find_meta::<MetaCursor>().map(|meta| {
                let mut cursor = receive.cursor.lock();
                cursor.known = true;
                let seen = meta.is_valid().then(|| meta.position());
                cursor.at = seen.map(|at| (at.x, at.y));
                // It only comes when it changes.
                if let Some(shape) = meta.bitmap() {
                    cursor.image = image(meta, shape).map(Arc::new);
                }
            });
            let spoiled = buffer
                .find_meta::<MetaHeader>()
                .is_some_and(|header| header.flags().contains(MetaHeaderFlags::CORRUPTED));
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            let spoiled = spoiled || data.chunk().flags().contains(ChunkFlags::CORRUPTED);
            let stride = data.chunk().stride();
            let start = data.chunk().offset() as usize;
            let length = data.chunk().size() as usize;
            let size = info.size();
            if spoiled || length == 0 || size.width == 0 {
                if pointed.is_some() {
                    receive.point();
                }
                return;
            }
            if stride <= 0 || !matches!(info.format(), VideoFormat::BGRx | VideoFormat::BGRA) {
                receive.fail("Unsupported PipeWire frame layout");
                return;
            }
            if let Some(bytes) = data
                .data()
                .and_then(|b| b.get(start..start.saturating_add(length)))
            {
                receive.push(size.width, size.height, stride as usize, bytes);
            } else {
                receive.fail("The desktop didn’t supply readable screen pixels");
            }
        })
        .register()?;
    let format = pod::object!(
        SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA
        ),
        pod::property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: fps, denom: 1 },
            Fraction { num: 0, denom: 1 },
            Fraction { num: 240, denom: 1 }
        )
    );
    let params = pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &pod::Value::Object(format),
    )?
    .0
    .into_inner();
    stream.connect(
        Direction::Input,
        Some(shared.node),
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut [Pod::from_bytes(&params).context("Invalid PipeWire format")?],
    )?;
    let start = Instant::now();
    let mut flows = true;
    while !feed.done() {
        if shared.ended() {
            feed.fail(super::ENDED);
            break;
        }
        // The desktop copies nothing while someone chooses. It begins again
        // with the whole picture, even if nothing on the screen moves.
        if feed.needs_pixels() != flows {
            flows = !flows;
            stream.set_active(flows)?;
        }
        let wait = Duration::from_millis(if flows { 100 } else { 10 });
        ensure!(
            feed.started() || start.elapsed() < PATIENCE,
            "This source sends no picture. Choose another one"
        );
        ensure!(
            event_loop.loop_().iterate(pw::loop_::Timeout::Finite(wait)) >= 0,
            "PipeWire disconnected"
        );
    }
    Ok(())
}

fn x11(feed: &Feed, target: Display, fps: u32) -> Result<()> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder},
    };
    let (conn, screen) = x11rb::connect(None)?;
    let setup = conn.setup();
    let root = &setup.roots[screen];
    ensure!(
        setup.image_byte_order == ImageOrder::LSB_FIRST
            && setup
                .pixmap_formats
                .iter()
                .any(|f| f.depth == root.root_depth && f.bits_per_pixel == 32)
            && root
                .allowed_depths
                .iter()
                .flat_map(|d| &d.visuals)
                .any(|v| v.visual_id == root.root_visual
                    && v.red_mask == 0xff0000
                    && v.blue_mask == 255),
        "This X11 visual does not support 32-bit BGR capture"
    );
    let period = Duration::from_secs_f64(1. / fps as f64);
    feed.clear(None);
    while !feed.done() {
        if !feed.needs_pixels() {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        let start = Instant::now();
        let image = conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                root.root,
                target.x.try_into()?,
                target.y.try_into()?,
                target.w.try_into()?,
                target.h.try_into()?,
                u32::MAX,
            )?
            .reply()?;
        feed.push(target.w, target.h, target.w as usize * 4, &image.data);
        thread::sleep(period.saturating_sub(start.elapsed()));
    }
    Ok(())
}
