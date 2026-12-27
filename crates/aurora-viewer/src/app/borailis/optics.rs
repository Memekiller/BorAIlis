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

    /// A picture with the interface is being taken: the person's windows
    /// on the agent stay out of it.
    pub(super) fn pictures_interface(&self) -> bool {
        self.flight.as_ref().is_some_and(|f| f.shot.ui && f.job.is_none())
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

/// The viewer's own near plane (Camera::new).
const NEAR: f32 = 0.1;
/// An overhead picture taken under a roof is cut this far above our feet:
/// over our head and most furniture, under the ceilings.
const CUT: f32 = 2.1;

/// The near plane for an eye looking straight down from `eye` on feet at
/// `feet`, with a ceiling at `roof`; none when nothing is to be cut.
fn cut_plane(eye: f32, feet: f32, roof: Option<f32>) -> Option<f32> {
    let roof = roof.filter(|r| *r < eye)?;
    let cut = (feet + CUT).min(roof - 0.05);
    (eye - cut > NEAR).then_some(eye - cut)
}

impl App {
    /// Once a frame: while the agent's own camera looks straight down on it
    /// from above a ceiling (`ibasho overhead`), what is above head height
    /// is left out, so that the picture shows the rooms like a plan and not
    /// their roof.
    pub(super) fn borailis_cutaway(&mut self) {
        let down = self.agent_bridge.camera_placed && self.camera.forward().normalize_or(Vec3::X).z < -0.98;
        let near = down.then(|| {
            let me = self.world.agent.position;
            let feet = me.z - self.pelvis_to_foot();
            let from = me.with_z(feet + 1.2);
            let up = self.camera.position.z - from.z;
            let roof = (up > 0.0)
                .then(|| self.scene.creation_surface(&self.world, (from, Vec3::Z), up, &mut Vec::new()))
                .flatten()
                .map(|(p, _)| p.z);
            cut_plane(self.camera.position.z, feet, roof)
        });
        self.camera.near = near.flatten().unwrap_or(NEAR);
    }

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
                    self.camera.near,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_roof_is_cut_and_under_its_ceiling() {
        assert_eq!(cut_plane(60.0, 20.0, None), None);
        // the ceiling is over the camera: it is in the room itself
        assert_eq!(cut_plane(24.0, 20.0, Some(25.0)), None);
        assert!((cut_plane(60.0, 20.0, Some(24.0)).expect("a cut") - 37.9).abs() < 1e-4);
        // a low one
        assert!((cut_plane(60.0, 20.0, Some(21.9)).expect("a cut") - 38.15).abs() < 1e-4);
    }
}
