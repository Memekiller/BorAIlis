//! The agent's pictures ("optics"): `LLViewerWindow saveSnapshot`, as
//! Ibasho's `look` and `shot` ask for it. One at a time: the renderer's
//! capture is asked for only while no other feature waits on it (the same
//! test as the Report Abuse window's), taken on a later frame, encoded to
//! PNG on a thread of its own and written into the sandbox
//! (`borailis_bridge::sandbox`), whose check the path already passed.

use super::super::App;
use borailis_bridge::Llsd;
use borailis_bridge::request::{Ticket, error};
use glam::Vec3;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Longer than any frame, shorter than Ibasho's 90 s wait.
const GIVE_UP: Duration = Duration::from_secs(60);

pub(crate) struct Shot {
    ticket: Ticket,
    path: PathBuf,
    ui: bool,
}

struct InFlight {
    shot: Shot,
    asked: Instant,
    /// The encoding and writing thread's answer, once the frame is taken.
    job: Option<crossbeam_channel::Receiver<Result<(), String>>>,
}

#[derive(Default)]
pub(crate) struct Optics {
    queue: VecDeque<Shot>,
    flight: Option<InFlight>,
}

impl Optics {
    pub(crate) fn ask(&mut self, ticket: Ticket, path: PathBuf, ui: bool) {
        self.queue.push_back(Shot { ticket, path, ui });
    }

    pub(crate) fn clear(&mut self) {
        self.queue.clear();
        self.flight = None;
    }
}

fn encode_and_write(w: u32, h: u32, px: Vec<u8>, path: PathBuf) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(w, h, px).ok_or("the captured frame has the wrong size")?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .to_rgb8()
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| format!("the picture couldn't be encoded ({e})"))?;
    borailis_bridge::sandbox::write_beside(&path, png.get_ref()).map_err(|e| format!("the picture couldn't be written ({e})"))
}

impl App {
    /// Once a frame: a written picture answered, a taken frame sent to be
    /// written, the next one asked for.
    pub(super) fn borailis_optics(&mut self) {
        let now = Instant::now();
        let mut done: Option<(Ticket, Llsd)> = None;
        if let Some(f) = &mut self.agent_bridge.optics.flight {
            if let Some(rx) = &f.job {
                if let Ok(result) = rx.try_recv() {
                    let body = match result {
                        Ok(()) => {
                            log::info!("agent bridge: picture written to {}", f.shot.path.display());
                            let mut m = Llsd::new_map();
                            m.insert("ok", true);
                            m
                        }
                        Err(e) => error(e),
                    };
                    done = Some((f.shot.ticket.clone(), body));
                }
            } else if let Some(g) = self.gfx.as_mut()
                && let Some((w, h, px)) = g.renderer.captured.take()
            {
                // the frame just drawn is the picture: the renderer and the
                // camera still stand where it was drawn from
                let (fw, fh) = (w as f32, h as f32);
                let rays = [(0.0, 0.0), (fw, 0.0), (0.0, fh), (fw, fh)].map(|(x, y)| g.renderer.cursor_ray(x, y));
                let view = super::click::View::new(
                    borailis_bridge::ops::shot_name(&f.shot.path),
                    self.world.main_region,
                    self.camera.position,
                    self.camera.forward().normalize_or(Vec3::X),
                    rays,
                );
                if let Some(v) = view {
                    self.agent_bridge.views.keep(v);
                }
                let (tx, rx) = crossbeam_channel::bounded(1);
                let path = f.shot.path.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(encode_and_write(w, h, px, path));
                });
                f.job = Some(rx);
            } else if now.saturating_duration_since(f.asked) > GIVE_UP {
                done = Some((f.shot.ticket.clone(), error("no frame was drawn to take the picture from")));
            }
        }
        if let Some((ticket, body)) = done {
            self.agent_bridge.optics.flight = None;
            if let Some(b) = self.agent_bridge.bridge.as_mut() {
                b.answer(&ticket, body);
            }
        }
        if self.agent_bridge.optics.flight.is_some() || self.agent_bridge.optics.queue.is_empty() {
            return;
        }
        // the renderer's capture is free, as the Report Abuse window asks it
        let busy = self.report_abuse.capture_pending
            || self.inventory_images.auto_capture_pending
            || self.inventory_images.capturing.is_some()
            || self.scene_capture_pending;
        let Some(g) = self.gfx.as_mut() else {
            return;
        };
        if busy || g.renderer.capture_request || g.renderer.capture_scene || g.renderer.captured.is_some() {
            return;
        }
        let Some(shot) = self.agent_bridge.optics.queue.pop_front() else {
            return;
        };
        if shot.ui {
            g.renderer.capture_request = true;
        } else {
            g.renderer.capture_scene = true;
        }
        self.agent_bridge.optics.flight = Some(InFlight {
            shot,
            asked: now,
            job: None,
        });
    }
}
