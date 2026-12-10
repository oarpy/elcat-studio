//! Live preview: a GStreamer pipeline ending in an appsink whose RGBA frames
//! are shown in a `gtk::Picture`, optionally with a second branch that
//! records to a file.

use std::cell::RefCell;
use std::rc::Rc;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use gtk4 as gtk;
use gtk4::{gdk, glib};

use crate::backend::VideoSource;

/// Width frames are scaled to for the preview; height follows the aspect ratio.
const PREVIEW_WIDTH: u32 = 960;

struct Frame {
    width: i32,
    height: i32,
    stride: usize,
    data: Vec<u8>,
}

/// The GStreamer description of the pipeline for a source; `record` adds a
/// branch (see `recording::branch`).
pub fn pipeline_description(source: &VideoSource, record: Option<&str>) -> String {
    let input = match source {
        VideoSource::Device(path) => format!("v4l2src device=\"{}\" ! decodebin", path.display()),
        VideoSource::TestPattern => {
            "videotestsrc is-live=true pattern=smpte ! video/x-raw,width=1280,height=720,framerate=30/1".to_string()
        }
    };
    let preview = format!(
        "{input} ! tee name=t \
         t. ! queue leaky=downstream max-size-buffers=2 ! videoconvert ! videoscale \
         ! video/x-raw,format=RGBA,width={PREVIEW_WIDTH},pixel-aspect-ratio=1/1 \
         ! appsink name=sink max-buffers=1 drop=true sync=false"
    );
    match record {
        Some(branch) => format!("{preview} {branch}"),
        None => preview,
    }
}

/// Whether GStreamer has an element factory called `name`.
pub fn has_element(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}

type Done = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

/// A running preview. Dropping it stops the pipeline at once; use
/// [`Preview::finish`] to close a recording properly first.
pub struct Preview {
    pipeline: gst::Pipeline,
    _bus_watch: gst::bus::BusWatchGuard,
    on_eos: Done,
}

impl Preview {
    /// Starts streaming `source` into `picture`; `on_error` receives pipeline
    /// errors (for example a device in use by another program).
    pub fn start(
        source: &VideoSource,
        record: Option<&str>,
        picture: &gtk::Picture,
        on_error: impl Fn(String) + 'static,
    ) -> Result<Preview, String> {
        let pipeline = gst::parse::launch(&pipeline_description(source, record))
            .map_err(|e| format!("cannot build the preview: {e}"))?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "the preview is not a pipeline".to_string())?;
        let sink = pipeline
            .by_name("sink")
            .and_then(|e| e.downcast::<gst_app::AppSink>().ok())
            .ok_or("the preview has no appsink")?;

        let (sender, receiver) = async_channel::bounded::<Frame>(1);
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let info = gst_video::VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::NotNegotiated)?;
                    let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                    let frame = Frame {
                        width: info.width() as i32,
                        height: info.height() as i32,
                        stride: info.stride()[0] as usize,
                        data: map.as_slice().to_vec(),
                    };
                    // A full channel means the UI has not shown the last frame yet: drop this one.
                    let _ = sender.try_send(frame);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );

        let picture = picture.downgrade();
        glib::spawn_future_local(async move {
            while let Ok(frame) = receiver.recv().await {
                let Some(picture) = picture.upgrade() else {
                    break;
                };
                let texture = gdk::MemoryTexture::new(
                    frame.width,
                    frame.height,
                    gdk::MemoryFormat::R8g8b8a8,
                    &glib::Bytes::from_owned(frame.data),
                    frame.stride,
                );
                picture.set_paintable(Some(&texture));
            }
        });

        let on_eos: Done = Rc::default();
        let bus = pipeline.bus().ok_or("the preview has no bus")?;
        let eos = on_eos.clone();
        let bus_watch = bus
            .add_watch_local(move |_, message| {
                match message.view() {
                    gst::MessageView::Error(err) => on_error(format!("Video stopped: {}", err.error())),
                    gst::MessageView::Eos(_) => {
                        if let Some(done) = eos.borrow_mut().take() {
                            done();
                        }
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .map_err(|e| e.to_string())?;

        pipeline.set_state(gst::State::Playing).map_err(|_| "cannot start the video".to_string())?;
        Ok(Preview { pipeline, _bus_watch: bus_watch, on_eos })
    }

    /// The camera's format as the pipeline negotiated it, such as
    /// "1920 × 1080 · 30 fps", once frames flow.
    pub fn source_description(&self) -> Option<String> {
        let caps = self.pipeline.by_name("t")?.static_pad("sink")?.current_caps()?;
        let s = caps.structure(0)?;
        let (width, height) = (s.get::<i32>("width").ok()?, s.get::<i32>("height").ok()?);
        let fps = s
            .get::<gst::Fraction>("framerate")
            .ok()
            .filter(|f| f.denom() != 0 && f.numer() != 0)
            .map(|f| format!(" · {} fps", (f.numer() as f64 / f.denom() as f64).round()));
        Some(format!("{width} × {height}{}", fps.unwrap_or_default()))
    }

    /// Ends the stream so that a recording's file is completed, then calls
    /// `done` (after at most five seconds, even if the end never arrives).
    /// The preview is stopped when `done` runs or when this is dropped.
    pub fn finish(self, done: impl FnOnce() + 'static) {
        let finished: Done = self.on_eos.clone();
        let preview = Rc::new(RefCell::new(Some(self)));
        let stop = {
            let preview = preview.clone();
            move || {
                preview.borrow_mut().take();
                done();
            }
        };
        *finished.borrow_mut() = Some(Box::new(stop));
        if let Some(p) = preview.borrow().as_ref() {
            p.pipeline.send_event(gst::event::Eos::new());
        }
        glib::timeout_add_seconds_local_once(5, move || {
            if let Some(stop) = finished.borrow_mut().take() {
                stop();
            }
        });
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn describes_device_and_test_pipelines() {
        let device = pipeline_description(&VideoSource::Device(PathBuf::from("/dev/video0")), None);
        assert!(device.starts_with("v4l2src device=\"/dev/video0\" ! decodebin ! tee name=t"));
        assert!(device.ends_with("appsink name=sink max-buffers=1 drop=true sync=false"));
        assert!(pipeline_description(&VideoSource::TestPattern, None).starts_with("videotestsrc"));
        let recording = pipeline_description(&VideoSource::TestPattern, Some("t. ! fakesink"));
        assert!(recording.ends_with("sync=false t. ! fakesink"));
    }
}
