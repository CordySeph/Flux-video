mod aniskip;
mod metadata;

use slint::{Image, SharedPixelBuffer, Rgb8Pixel, ComponentHandle, StandardListViewItem, ModelRc, VecModel};
use gstreamer as gst;
use gstreamer_video as gst_video;
use gstreamer_app as gst_app;
use gst::prelude::*;
use gst_video::VideoFrameExt;
use std::sync::{Arc, Mutex};
use std::rc::Rc;
use std::path::PathBuf;

use std::sync::atomic::{AtomicU64, Ordering};

slint::include_modules!();

struct PlaylistState {
    paths: Vec<PathBuf>,
    current_index: Option<usize>,
}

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

fn load_track(
    idx: usize,
    pipeline: &gst::Pipeline,
    playlist: &Arc<Mutex<PlaylistState>>,
    app_weak: &slint::Weak<AppWindow>,
    skip_times: &Arc<Mutex<Vec<aniskip::SkipTime>>>,
) {
    let mut state = playlist.lock().unwrap();
    if idx >= state.paths.len() { return; }
    
    state.current_index = Some(idx);
    let path = state.paths[idx].clone();
    let filename = path.file_name().unwrap().to_string_lossy().to_string();
    
    // Reset skip times
    {
        let mut st = skip_times.lock().unwrap();
        st.clear();
    }

    // Fetch new skip times
    let meta = metadata::parse_filename(&filename);
    if let Some(ep) = meta.episode {
        let skip_times_fetch = skip_times.clone();
        tokio::spawn(async move {
            if let Ok(times) = aniskip::fetch_skip_times(52299, ep).await {
                let mut st = skip_times_fetch.lock().unwrap();
                *st = times;
            }
        });
    }

    // Load in GStreamer
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let _ = pipeline.set_state(gst::State::Null);
    pipeline.set_property("uri", &uri);
    let _ = pipeline.set_state(gst::State::Playing);

    // Update UI
    let app_weak = app_weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = app_weak.upgrade() {
            app.set_status_text(filename.into());
            app.set_is_playing(true);
            app.set_current_index(idx as i32);
        }
    });
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize GStreamer
    gst::init()?;

    let app = AppWindow::new()?;
    let app_weak = app.as_weak();

    // Shared state
    let skip_times = Arc::new(Mutex::new(Vec::<aniskip::SkipTime>::new()));
    let playlist = Arc::new(Mutex::new(PlaylistState {
        paths: Vec::new(),
        current_index: None,
    }));

    // Setup GStreamer Playbin manually
    let pipeline = gst::ElementFactory::make("playbin")
        .name("playbin")
        .build()
        .map_err(|_| anyhow::anyhow!("Failed to create playbin"))?;
    let pipeline = pipeline.downcast::<gst::Pipeline>().map_err(|_| anyhow::anyhow!("Failed to downcast pipeline"))?;
    
    let sink = gst_app::AppSink::builder()
        .name("sink")
        .build();
    
    let videoconvert = gst::ElementFactory::make("videoconvert").build()?;
    let videoscale = gst::ElementFactory::make("videoscale").build()?;
    let videorate = gst::ElementFactory::make("videorate").build()?;
    let queue = gst::ElementFactory::make("queue").build()?;

    let sink_bin = gst::Bin::new();
    sink_bin.add_many(&[&queue, &videoconvert, &videoscale, &videorate, sink.upcast_ref::<gst::Element>()]).unwrap();
    gst::Element::link_many(&[&queue, &videoconvert, &videoscale, &videorate, sink.upcast_ref::<gst::Element>()]).unwrap();
    
    let pad = queue.static_pad("sink").expect("Failed to get sink pad");
    let ghost_pad = gst::GhostPad::builder_with_target(&pad).expect("GPB").name("sink").build();
    sink_bin.add_pad(&ghost_pad).unwrap();
    
    pipeline.set_property("video-sink", &sink_bin);

    sink.set_caps(Some(&gst_video::VideoCapsBuilder::new().format(gst_video::VideoFormat::Rgb).build()));

    let app_weak_frame = app_weak.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let caps = sample.caps().ok_or(gst::FlowError::Error)?;
                let info = gst_video::VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::Error)?;
                let frame = gst_video::VideoFrame::from_buffer_readable(buffer.to_owned(), &info).map_err(|_| gst::FlowError::Error)?;

                let width = info.width() as usize;
                let height = info.height() as usize;
                let mut pixel_buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width as u32, height as u32);
                let stride = frame.plane_stride()[0] as usize;
                let data = frame.plane_data(0).unwrap();
                let dest = pixel_buffer.make_mut_bytes();
                
                for y in 0..height {
                    let src_start = y * stride;
                    let dest_start = y * width * 3;
                    dest[dest_start..dest_start + width * 3].copy_from_slice(&data[src_start..src_start + width * 3]);
                }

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
            if let Some(app) = app_weak_play.upgrade() { app.set_is_playing(false); }
        } else {
            let _ = p_play.set_state(gst::State::Playing);
            if let Some(app) = app_weak_play.upgrade() { app.set_is_playing(true); }
        }
    });

    let p_stop = pipeline.clone();
    let app_weak_stop = app_weak.clone();
    app.on_stop(move || {
        let _ = p_stop.set_state(gst::State::Null);
        if let Some(app) = app_weak_stop.upgrade() {
            app.set_is_playing(false);
            app.set_position(0);
            app.set_position_str("00:00".into());
        }
    });

    let p_open = pipeline.clone();
    let app_weak_open = app_weak.clone();
    let playlist_open = playlist.clone();
    let skip_times_open = skip_times.clone();
    app.on_open_file(move || {
        let files = rfd::FileDialog::new()
            .add_filter("Video", &["mp4", "mkv", "avi", "webm"])
            .pick_files();
        
        if let Some(paths) = files {
            let mut state = playlist_open.lock().unwrap();
            state.paths = paths;
            
            // Update UI list
            let items: Vec<StandardListViewItem> = state.paths.iter()
                .map(|p| StandardListViewItem::from(p.file_name().unwrap().to_string_lossy().to_string().as_str()))
                .collect();
            
            let app_weak = app_weak_open.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = app_weak.upgrade() {
                    let model = Rc::new(VecModel::from(items));
                    app.set_playlist_items(ModelRc::from(model));
                }
            });

            drop(state); // Unlock before loading
            load_track(0, &p_open, &playlist_open, &app_weak_open, &skip_times_open);
        }
    });

    let p_select = pipeline.clone();
    let app_weak_select = app_weak.clone();
    let playlist_select = playlist.clone();
    let skip_times_select = skip_times.clone();
    app.on_select_item(move |idx| {
        load_track(idx as usize, &p_select, &playlist_select, &app_weak_select, &skip_times_select);
    });

    let p_next = pipeline.clone();
    let app_weak_next = app_weak.clone();
    let playlist_next = playlist.clone();
    let skip_times_next = skip_times.clone();
    
    // We need a shared way to trigger "next"
    let trigger_next = {
        let p = p_next.clone();
        let aw = app_weak_next.clone();
        let pl = playlist_next.clone();
        let st = skip_times_next.clone();
        move || {
            let state = pl.lock().unwrap();
            if let Some(curr) = state.current_index {
                let next_idx = curr + 1;
                if next_idx < state.paths.len() {
                    drop(state);
                    load_track(next_idx, &p, &pl, &aw, &st);
                }
            }
        }
    };

    let trigger_next_btn = trigger_next.clone();
    app.on_next(move || {
        trigger_next_btn();
    });

    let p_prev = pipeline.clone();
    let app_weak_prev = app_weak.clone();
    let playlist_prev = playlist.clone();
    let skip_times_prev = skip_times.clone();
    app.on_previous(move || {
        let state = playlist_prev.lock().unwrap();
        if let Some(curr) = state.current_index {
            if curr > 0 {
                let prev_idx = curr - 1;
                drop(state);
                load_track(prev_idx, &p_prev, &playlist_prev, &app_weak_prev, &skip_times_prev);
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

    let app_weak_fs_1 = app_weak.clone();
    app.on_toggle_fullscreen(move || {
        if let Some(app) = app_weak_fs_1.upgrade() {
            let is_fs = app.get_is_fullscreen();
            app.set_is_fullscreen(!is_fs);
            let _ = app.window().set_fullscreen(!is_fs);
        }
    });

    let app_weak_fs_2 = app_weak.clone();
    app.on_toggle_playlist(move || {
        if let Some(app) = app_weak_fs_2.upgrade() {
            app.set_playlist_visible(!app.get_playlist_visible());
        }
    });

    app.on_key_pressed(|_| {});

    let idle_ms = Arc::new(AtomicU64::new(0));
    let idle_reset = idle_ms.clone();
    let app_weak_activity = app_weak.clone();
    app.on_user_activity(move || {
        idle_reset.store(0, Ordering::SeqCst);
        if let Some(app) = app_weak_activity.upgrade() {
            if !app.get_show_controls() {
                app.set_show_controls(true);
            }
        }
    });

    let p_sub = pipeline.clone();
    let app_weak_sub = app_weak.clone();
    app.on_toggle_subtitles(move || {
        if let Some(app) = app_weak_sub.upgrade() {
            let enabled = app.get_subtitles_enabled();
            
            // Get current flags (as integer to avoid GType mismatch issues)
            let current_flags: u32 = p_sub.property::<glib::Value>("flags").get::<u32>().unwrap_or(0x7); // Default to standard flags
            let text_flag: u32 = 4; // GST_PLAY_FLAG_TEXT is bit 2 (0x4)

            let new_flags = if enabled {
                current_flags & !text_flag
            } else {
                current_flags | text_flag
            };
            
            p_sub.set_property("flags", new_flags);
            
            if !enabled {
                p_sub.set_property("current-text", 0i32);
            }
            
            app.set_subtitles_enabled(!enabled);
        }
    });

    let p_select = pipeline.clone();
    app.on_select_subtitle(move |idx| {
        p_select.set_property("current-text", idx);
    });
    let p_timer = pipeline.clone();
    let skip_times_timer = skip_times.clone();
    let idle_timer_count = idle_ms.clone();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(100), move || {
        if let Some(app) = app_weak.upgrade() {
            // Update Position/Duration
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

            // Skip button logic (unchanged ...)
            let st = skip_times_timer.lock().unwrap();
            let show = st.iter().any(|i| {
                let start = (i.interval.start_time * 1000.0) as u64;
                let end = (i.interval.end_time * 1000.0) as u64;
                current_pos_ms >= start && current_pos_ms <= end && i.skip_type == "op"
            });
            app.set_show_skip_button(show);

            // Auto-hide controls logic
            let current_idle = idle_timer_count.fetch_add(100, Ordering::SeqCst);
            if app.get_is_fullscreen() && current_idle >= 3000 {
                if app.get_show_controls() {
                    app.set_show_controls(false);
                }
            } else {
                if !app.get_show_controls() {
                    app.set_show_controls(true);
                }
            }
        }
    });

    let bus = pipeline.bus().expect("Bus fail");
    let trigger_next_bus = trigger_next.clone();
    let _bus_guard = bus.add_watch(move |_, msg| {
        use gst::MessageView;
        if let MessageView::Eos(_) = msg.view() {
            let next = trigger_next_bus.clone();
            let _ = slint::invoke_from_event_loop(move || {
                next();
            });
        }
        gst::glib::ControlFlow::Continue
    })?;

    app.set_status_text("Ready".into());
    app.run()?;
    pipeline.set_state(gst::State::Null)?;
    Ok(())
}
