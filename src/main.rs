mod aniskip;
mod metadata;

use slint::{Image, SharedPixelBuffer, Rgb8Pixel, ComponentHandle};
use gstreamer as gst;
use gstreamer_video as gst_video;
use gstreamer_app as gst_app;
use gst::prelude::*;
use std::sync::{Arc, Mutex};

slint::include_modules!();

fn format_duration(ms: u64) -> String {
    let seconds = (ms / 1000) % 60;
    let minutes = (ms / (1000 * 60)) % 60;
    let hours = ms / (1000 * 60 * 60);
    if hours > 0 {
        format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
    } else {
        format!("{:02}:{:02}", minutes, seconds)
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize GStreamer
    gst::init()?;

    let app = AppWindow::new()?;
    let app_weak = app.as_weak();

    // Shared state
    let skip_times = Arc::new(Mutex::new(Vec::<aniskip::SkipTime>::new()));

    // Setup GStreamer Playbin manually for better control
    let pipeline = gst::ElementFactory::make("playbin")
        .name("playbin")
        .build()
        .map_err(|_| anyhow::anyhow!("Failed to create playbin"))?;
    let pipeline = pipeline.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("Failed to downcast pipeline"))?;
    
    // Create the video sink bin
    let sink = gst_app::AppSink::builder()
        .name("sink")
        .build();
    
    let videoconvert = gst::ElementFactory::make("videoconvert")
        .build()
        .map_err(|_| anyhow::anyhow!("Failed to create videoconvert"))?;
    
    let sink_bin = gst::Bin::new();
    sink_bin.add(&videoconvert).unwrap();
    sink_bin.add(sink.upcast_ref::<gst::Element>()).unwrap();
    videoconvert.link(sink.upcast_ref::<gst::Element>()).unwrap();
    
    // Add ghost pad to the bin
    let pad = videoconvert.static_pad("sink").expect("Failed to get sink pad from videoconvert");
    let ghost_pad = gst::GhostPad::builder_with_target(&pad)
        .expect("Failed to create ghost pad builder")
        .name("sink")
        .build();
    sink_bin.add_pad(&ghost_pad).unwrap();
    
    pipeline.set_property("video-sink", &sink_bin);

    sink.set_caps(Some(&gst_video::VideoCapsBuilder::new()
        .format(gst_video::VideoFormat::Rgb)
        .build()));

    // Frame Callback
    let app_weak_frame = app_weak.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let caps = sample.caps().ok_or(gst::FlowError::Error)?;
                let info = gst_video::VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::Error)?;

                let frame = gst_video::VideoFrame::from_buffer_readable(buffer.to_owned(), &info)
                    .map_err(|_| gst::FlowError::Error)?;

                let mut pixel_buffer = SharedPixelBuffer::<Rgb8Pixel>::new(info.width(), info.height());
                pixel_buffer.make_mut_bytes().copy_from_slice(frame.plane_data(0).unwrap());

                let app_weak = app_weak_frame.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(app) = app_weak.upgrade() {
                        app.set_video_frame(Image::from_rgb8(pixel_buffer));
                    }
                });

                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );

    let pipeline = Arc::new(pipeline);

    // UI Callbacks
    let p_play = pipeline.clone();
    let app_weak_play = app_weak.clone();
    app.on_play_pause(move || {
        let state = p_play.state(gst::ClockTime::from_mseconds(100)).1;
        if state == gst::State::Playing {
            let _ = p_play.set_state(gst::State::Paused);
            if let Some(app) = app_weak_play.upgrade() {
                app.set_is_playing(false);
            }
        } else {
            let _ = p_play.set_state(gst::State::Playing);
            if let Some(app) = app_weak_play.upgrade() {
                app.set_is_playing(true);
            }
        }
    });

    let p_open = pipeline.clone();
    let app_weak_open = app_weak.clone();
    let skip_times_open = skip_times.clone();
    app.on_open_file(move || {
        let file = rfd::FileDialog::new()
            .add_filter("Video", &["mp4", "mkv", "avi", "webm"])
            .pick_file();
        
        if let Some(path) = file {
            let filename = path.file_name().unwrap().to_string_lossy();
            let meta = metadata::parse_filename(&filename);
            
            // Clear previous skip times
            {
                let mut st = skip_times_open.lock().unwrap();
                st.clear();
            }

            // Fetch skip times if episode found
            if let Some(ep) = meta.episode {
                println!("Detected Episode: {}", ep);
                let skip_times_fetch = skip_times_open.clone();
                // For now, we use a placeholder MAL ID (e.g., 52299 for Solo Leveling)
                // We'll need a way to let user set this or search.
                tokio::spawn(async move {
                    if let Ok(times) = aniskip::fetch_skip_times(52299, ep).await {
                        let mut st = skip_times_fetch.lock().unwrap();
                        *st = times;
                        println!("Fetched {} skip intervals", st.len());
                    }
                });
            }

            let uri = format!("file://{}", path.to_str().unwrap());
            let _ = p_open.set_state(gst::State::Null);
            p_open.set_property("uri", &uri);
            let _ = p_open.set_state(gst::State::Playing);
            
            if let Some(app) = app_weak_open.upgrade() {
                app.set_status_text(filename.to_string().into());
                app.set_is_playing(true);
            }
        }
    });

    let p_seek = pipeline.clone();
    app.on_seek(move |val| {
        let position = gst::ClockTime::from_mseconds(val as u64);
        let _ = p_seek.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, position);
    });

    let p_skip = pipeline.clone();
    let skip_times_btn = skip_times.clone();
    app.on_skip_intro(move || {
        let pos_ms = p_skip.query_position::<gst::ClockTime>().unwrap_or_default().mseconds();
        let st = skip_times_btn.lock().unwrap();
        if let Some(interval) = st.iter().find(|i| {
            let start = (i.interval.start_time * 1000.0) as u64;
            let end = (i.interval.end_time * 1000.0) as u64;
            pos_ms >= start && pos_ms <= end
        }) {
            let seek_to = gst::ClockTime::from_mseconds((interval.interval.end_time * 1000.0) as u64);
            let _ = p_skip.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, seek_to);
        }
    });

    // Timer to update position/duration and check for skip button
    let app_weak_timer = app_weak.clone();
    let p_timer = pipeline.clone();
    let skip_times_timer = skip_times.clone();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
        if let Some(app) = app_weak_timer.upgrade() {
            let mut current_pos_ms = 0;
            if let Some(pos) = p_timer.query_position::<gst::ClockTime>() {
                current_pos_ms = pos.mseconds();
                app.set_position(current_pos_ms as i64);
                app.set_position_str(format_duration(current_pos_ms).into());
            }
            if let Some(dur) = p_timer.query_duration::<gst::ClockTime>() {
                let dur_ms = dur.mseconds();
                app.set_duration(dur_ms as i64);
                app.set_duration_str(format_duration(dur_ms).into());
            }

            // Check if we should show skip button
            let st = skip_times_timer.lock().unwrap();
            let show = st.iter().any(|i| {
                let start = (i.interval.start_time * 1000.0) as u64;
                let end = (i.interval.end_time * 1000.0) as u64;
                current_pos_ms >= start && current_pos_ms <= end && i.skip_type == "op"
            });
            app.set_show_skip_button(show);
        }
    });

    // Bus handling for EOS
    let bus = pipeline.bus().expect("Pipeline has no bus");
    let app_weak_bus = app_weak.clone();
    let _bus_guard = bus.add_watch(move |_, msg| {
        use gst::MessageView;
        if let MessageView::Eos(_) = msg.view() {
            let app_weak = app_weak_bus.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = app_weak.upgrade() {
                    app.set_is_playing(false);
                }
            });
        }
        gst::glib::ControlFlow::Continue
    })?;

    app.set_status_text("Ready".into());
    app.run()?;

    pipeline.set_state(gst::State::Null)?;
    Ok(())
}
