//! The agent's uploads: textures, sounds, animations and models, from the
//! sandbox folders only (`borailis_bridge::sandbox::upload_source` has let
//! each named file through). A worker reads and encodes; the price is the
//! grid's, checked against `max_cost` and the balance before anything is
//! sent. No window asks: the agent spends its own L$.

use super::super::App;
use super::waits::{Step, Wait};
use crate::imports::{Imports, files, mesh, sound};
use crate::world::inventory::actions as rules;
use aurora_assets::{AssetError, import_sound, import_texture};
use aurora_net::inventory::mesh_upload;
use aurora_net::inventory::upload::{Kind, Permissions, Prices, Request};
use aurora_net::{NetCommand, NetEvent};
use borailis_bridge::Llsd;
use borailis_bridge::ops::make::{MeshArgs, NextPerms, UploadArgs};
use borailis_bridge::request::{Ticket, error};
use crossbeam_channel::{Receiver, TryRecvError};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// The levels of detail by name, highest first, with their slot in a draft.
const LEVELS: [(&str, usize); 4] = [("high", 3), ("med", 2), ("low", 1), ("lowest", 0)];
/// Physics from a file (`mesh::Options::physics_source`).
const PHYSICS_FILE: i32 = 5;

/// A file made ready by the worker.
enum Ready {
    Asset { data: Vec<u8>, size: Option<(u32, u32)> },
    Mesh { upload: mesh_upload::Request, lods: Llsd },
}

/// What is asked of an upload besides its file.
struct Terms {
    name: String,
    max_cost: Option<i32>,
    quote: bool,
    timeout: f32,
}

pub(super) struct Encoding {
    done: Receiver<Result<Ready, String>>,
    kind: Kind,
    folder: Uuid,
    desc: String,
    rights: Permissions,
    terms: Option<Terms>,
}

pub(super) struct MeshQuote {
    pub request: Uuid,
    lods: Llsd,
    terms: Option<Terms>,
}

/// An upload sent: its answer so far.
pub(super) struct Sent {
    request: Uuid,
    kind: Kind,
    reply: Llsd,
}

fn kind_of(path: &Path) -> Result<Kind, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "tga" | "bmp" | "jpg" | "jpeg" => Ok(Kind::Texture),
        "wav" => Ok(Kind::Sound),
        "anim" => Ok(Kind::Animation),
        _ => Err("only png, tga, bmp, jpg, wav and anim files are uploaded (models: uploadMesh)".into()),
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Sound => "sound",
        Kind::Animation => "animation",
        Kind::Mesh => "mesh",
        _ => "texture",
    }
}

/// The item's name: as asked, else the file's, printable and short enough.
fn item_name(asked: Option<String>, path: &Path) -> String {
    let name = asked.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let mut out = String::new();
    for c in name.trim().chars().map(|c| if c.is_control() || c == '|' { '_' } else { c }) {
        if out.len() + c.len_utf8() > 63 {
            break;
        }
        out.push(c);
    }
    if out.is_empty() { "upload".into() } else { out }
}

fn encode(path: &Path, kind: Kind, options: import_texture::Options, sound_limit: u32) -> Result<Ready, String> {
    let text = |e: aurora_assets::AssetError| e.to_string();
    let bytes = std::fs::read(path).map_err(|_| "the file can't be read".to_owned())?;
    match kind {
        Kind::Texture => {
            let pixels = import_texture::decode(&bytes).map_err(text)?;
            let pixels = import_texture::prepare(&pixels, options).map_err(text)?;
            Ok(Ready::Asset {
                size: Some((pixels.width, pixels.height)),
                data: import_texture::encode(&pixels, options).map_err(text)?,
            })
        }
        Kind::Sound => {
            let sound = import_sound::decode_wav(&bytes, sound::SOURCE_LIMIT).map_err(text)?;
            if sound.duration() > sound_limit as f32 {
                return Err(format!("the sound is {:.1} s long; at most {sound_limit} s", sound.duration()));
            }
            Ok(Ready::Asset {
                data: sound.encode().map_err(text)?,
                size: None,
            })
        }
        _ => {
            let (animation, bytes) = aurora_assets::prepare_animation_upload(&bytes).map_err(text)?;
            Ok(Ready::Asset {
                data: aurora_assets::rewrite_animation_upload(&bytes, &animation).map_err(text)?,
                size: None,
            })
        }
    }
}

thread_local! {
    /// While this thread reads a model of the agent's: the folder it may
    /// read from, and whether the model named a file outside it.
    static CONFINED: RefCell<Option<(PathBuf, bool)>> = const { RefCell::new(None) };
}

/// Every file a model names, resolved, before it is read (imports/files.rs):
/// the importer follows `..` and links, which would lead the agent out of
/// its sandbox. Only its own uploads are held to this.
pub(crate) fn confined(file: &Path) -> Result<(), AssetError> {
    CONFINED.with_borrow_mut(|c| match c {
        Some((root, refused)) if !file.starts_with(&root) => {
            *refused = true;
            Err(AssetError::invalid("a file outside the model's folder"))
        }
        _ => Ok(()),
    })
}

/// A model file read, refused when it names anything outside its folder.
fn scene(path: &Path, limit: u32) -> Result<(aurora_assets::import_mesh::Scene, Images), String> {
    let bytes = std::fs::read(path).map_err(|_| "the model can't be read".to_owned())?;
    let root = path.parent().and_then(|p| p.canonicalize().ok()).ok_or("the model has no folder")?;
    CONFINED.set(Some((root, false)));
    let read = files::mesh_scene(path, &bytes, false, None, limit);
    if CONFINED.take().is_some_and(|(_, refused)| refused) {
        return Err("the model names files outside its own folder; put them beside it".into());
    }
    read.map_err(|e| e.to_string())
}

type Images = std::collections::HashMap<usize, crate::imports::LocalImage>;

struct MeshJob {
    args: MeshArgs,
    name: String,
    folder: Uuid,
    textures_folder: Uuid,
    rights: Permissions,
    limit: u32,
}

fn prepare_mesh(job: &MeshJob) -> Result<Ready, String> {
    let (high, images) = scene(&job.args.path, job.limit)?;
    let mut draft = mesh::Draft::new(high, images);
    draft.options.scale = job.args.scale;
    draft.options.textures = job.args.textures;
    let [med, low, lowest, physics] = &job.args.levels;
    for (slot, path) in [(2, med), (1, low), (0, lowest)] {
        if let Some(path) = path {
            draft.lods[slot].file = Some(Arc::new(scene(path, job.limit)?.0));
            draft.lods[slot].source = mesh::LodSource::File;
        }
    }
    if let Some(path) = physics {
        draft.physics_file = Some(Arc::new(scene(path, job.limit)?.0));
        draft.options.physics_source = PHYSICS_FILE;
    }
    let prepared = mesh::prepare(&draft).map_err(|e| e.to_string())?;
    let mut lods = Llsd::new_map();
    for (name, slot) in LEVELS {
        let triangles: usize = prepared.lods.iter().filter_map(|l| l[slot].as_ref()).map(|m| m.triangles()).sum();
        lods.insert(name, triangles as i32);
    }
    let mut shape = Llsd::new_map();
    let triangles: usize = prepared.physics.iter().flatten().map(|m| m.triangles()).sum();
    shape.insert("tris", triangles as i32);
    shape.insert("from", if physics.is_some() { "file" } else { "hull" });
    lods.insert("physics", shape);
    let upload = mesh::request(
        &draft,
        &prepared,
        job.folder,
        job.textures_folder,
        &job.name,
        "",
        job.rights,
        import_texture::Options::default(),
    )
    .map_err(|e| e.to_string())?;
    Ok(Ready::Mesh { upload, lods })
}

/// Work off the frame loop, its result to be polled.
fn work(f: impl FnOnce() -> Result<Ready, String> + Send + 'static) -> Receiver<Result<Ready, String>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let spawned = std::thread::Builder::new().name("agent-upload".into()).spawn(move || {
        let _ = tx.send(f());
    });
    if let Err(e) = spawned {
        // the channel closes with it: `borailis_encoding_step` says so
        log::warn!("agent bridge: no upload worker ({e})");
    }
    rx
}

impl App {
    /// The folder asked for, or where the viewer puts this kind.
    fn borailis_upload_folder(&self, asked: Option<Uuid>, kind: Kind) -> Result<Uuid, String> {
        match asked {
            Some(f) if rules::destination(&self.world.inventory, f) => Ok(f),
            Some(_) => Err("folder_id isn't a folder of mine that takes items".into()),
            None => Ok(Imports::default_folder(&self.world, &self.settings.inventory, kind)),
        }
    }

    fn borailis_upload_rights(&self, kind: Kind, next: Option<NextPerms>) -> Permissions {
        use aurora_net::build::perm;
        let mut rights = self.settings.imports.permissions_for(kind);
        if let Some(n) = next {
            let bit = |on: bool, mask: u32| if on { mask } else { 0 };
            rights.next_owner = perm::MOVE | bit(n.modify, perm::MODIFY) | bit(n.copy, perm::COPY) | bit(n.transfer, perm::TRANSFER);
        }
        rights
    }

    fn borailis_prices(&self) -> Prices {
        let prices = if self.demo {
            self.imports.demo_prices()
        } else {
            self.world.login.as_ref().map(|l| Prices::from_login(&l.raw)).unwrap_or_default()
        };
        prices.with_fallback(self.world.upload_cost)
    }

    /// Why an upload at this price is not sent.
    fn borailis_upload_refusal(&mut self, cost: Option<i32>, max: Option<i32>) -> Option<String> {
        match (cost, max) {
            (None, _) => Some("the grid's upload price isn't known".into()),
            (Some(cost), Some(max)) if cost > max => Some(format!("it costs L${cost}, more than max_cost (L${max})")),
            // free is free, whatever the balance
            (Some(0), _) => None,
            (Some(cost), _) => self.borailis_afford(cost).err(),
        }
    }

    pub(super) fn borailis_upload(&mut self, ticket: &Ticket, a: UploadArgs) -> Option<Llsd> {
        let kind = match kind_of(&a.path) {
            Ok(k) => k,
            Err(e) => return Some(error(e)),
        };
        let folder = match self.borailis_upload_folder(a.folder, kind) {
            Ok(f) => f,
            Err(e) => return Some(error(e)),
        };
        let options = import_texture::Options {
            max_width: a.max_size,
            max_height: a.max_size,
            lossless_small: a.lossless,
            ..Default::default()
        };
        let limit = self.imports.sound_limit;
        let path = a.path.clone();
        let job = Encoding {
            done: work(move || encode(&path, kind, options, limit)),
            kind,
            folder,
            desc: a.desc,
            rights: self.borailis_upload_rights(kind, a.next_perms),
            terms: Some(Terms {
                name: item_name(a.name, &a.path),
                max_cost: a.max_cost,
                quote: a.quote,
                timeout: a.timeout,
            }),
        };
        self.agent_bridge.waits.push(ticket.clone(), a.timeout, Wait::Encoding(job));
        None
    }

    pub(super) fn borailis_upload_mesh(&mut self, ticket: &Ticket, a: MeshArgs) -> Option<Llsd> {
        let ext = a
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !["dae", "gltf", "glb"].contains(&ext.as_str()) {
            return Some(error("a model is a dae, gltf or glb file"));
        }
        let folder = match self.borailis_upload_folder(a.folder, Kind::Mesh) {
            Ok(f) => f,
            Err(e) => return Some(error(e)),
        };
        let rights = self.borailis_upload_rights(Kind::Mesh, None);
        let name = item_name(a.name.clone(), &a.path);
        let (max_cost, quote, timeout) = (a.max_cost, a.quote, a.timeout);
        let job = MeshJob {
            name: name.clone(),
            folder,
            textures_folder: Imports::default_folder(&self.world, &self.settings.inventory, Kind::Texture),
            rights,
            limit: self.settings.imports.mesh_model_limit,
            args: a,
        };
        let job = Encoding {
            done: work(move || prepare_mesh(&job)),
            kind: Kind::Mesh,
            folder,
            desc: String::new(),
            rights,
            terms: Some(Terms {
                name,
                max_cost,
                quote,
                timeout,
            }),
        };
        self.agent_bridge.waits.push(ticket.clone(), timeout, Wait::Encoding(job));
        None
    }

    pub(super) fn borailis_encoding_step(&mut self, job: &mut Encoding) -> Step {
        let ready = match job.done.try_recv() {
            Ok(Ok(ready)) => ready,
            Ok(Err(e)) => return Step::Done(error(e)),
            Err(TryRecvError::Empty) => return Step::Waiting,
            Err(TryRecvError::Disconnected) => return Step::Done(error("the file couldn't be made ready")),
        };
        let Some(terms) = job.terms.take() else {
            return Step::Done(error("the upload was already sent"));
        };
        let request = Uuid::new_v4();
        let (data, size) = match ready {
            Ready::Mesh { upload, lods } => {
                self.send(NetCommand::QuoteMesh { request, upload });
                let timeout = terms.timeout;
                let quote = MeshQuote {
                    request,
                    lods,
                    terms: Some(terms),
                };
                return Step::Next(Wait::MeshQuote(quote), timeout);
            }
            Ready::Asset { data, size } => (data, size),
        };
        let cost = self.borailis_prices().cost(job.kind, size.unwrap_or_default());
        let refusal = self.borailis_upload_refusal(cost, terms.max_cost);
        let mut reply = Llsd::new_map();
        reply.insert("name", terms.name.clone());
        reply.insert("type", kind_name(job.kind));
        if let Some(cost) = cost {
            reply.insert("cost", cost);
        }
        if let Some((w, h)) = size {
            reply.insert("width", w as i32);
            reply.insert("height", h as i32);
        }
        if terms.quote {
            if let Some(r) = refusal {
                reply.insert("refusal", r);
            }
            return Step::Done(reply);
        }
        let expected_cost = match (cost, refusal) {
            (Some(cost), None) => cost,
            (_, refusal) => return Step::Done(error(refusal.unwrap_or_default())),
        };
        self.send(NetCommand::UploadAsset {
            request,
            upload: Request {
                kind: job.kind,
                folder: job.folder,
                name: terms.name,
                description: job.desc.clone(),
                permissions: job.rights,
                expected_cost,
                data,
            },
        });
        let sent = Sent {
            request,
            kind: job.kind,
            reply,
        };
        Step::Next(Wait::Uploaded(sent), terms.timeout)
    }

    pub(super) fn borailis_mesh_quote_step(&mut self, q: &mut MeshQuote, landed: &[NetEvent]) -> Step {
        let answer = landed.iter().find_map(|ev| match ev {
            NetEvent::MeshQuoted { request, result } if *request == q.request => Some(result),
            _ => None,
        });
        let quote = match answer {
            None => return Step::Waiting,
            Some(Err(e)) => return Step::Done(error(e.to_string())),
            Some(Ok(quote)) => quote,
        };
        // the import window took this offer for one of its own gone stale,
        // and would give it back
        self.imports.discarded_quotes.retain(|token| *token != quote.token);
        let Some(terms) = q.terms.take() else {
            return Step::Done(error("the upload was already sent"));
        };
        let mut weights = Llsd::new_map();
        for (name, key) in [
            ("land_impact", "resource_cost"),
            ("streaming", "streaming_cost"),
            ("physics", "physics_cost"),
            ("server", "simulation_cost"),
            ("price_breakdown", "upload_price_breakdown"),
        ] {
            let v = quote.data.get(key);
            if !v.is_undef() {
                weights.insert(name, v.clone());
            }
        }
        let mut reply = Llsd::new_map();
        reply.insert("name", terms.name.clone());
        reply.insert("cost", quote.cost);
        reply.insert("weights", weights);
        reply.insert("lods", q.lods.clone());
        let refusal = self.borailis_upload_refusal(Some(quote.cost), terms.max_cost);
        if terms.quote || refusal.is_some() {
            self.send(NetCommand::DiscardMeshQuote(quote.token));
            if let Some(r) = refusal {
                if !terms.quote {
                    return Step::Done(error(r));
                }
                reply.insert("refusal", r);
            }
            return Step::Done(reply);
        }
        let request = Uuid::new_v4();
        self.send(NetCommand::UploadMesh {
            request,
            token: quote.token,
        });
        let sent = Sent {
            request,
            kind: Kind::Mesh,
            reply,
        };
        Step::Next(Wait::Uploaded(sent), terms.timeout)
    }

    pub(super) fn borailis_uploaded_step(&mut self, sent: &mut Sent, landed: &[NetEvent]) -> Step {
        let answer = landed.iter().find_map(|ev| match ev {
            NetEvent::AssetUploaded { request, result } if *request == sent.request => Some(result),
            _ => None,
        });
        let receipt = match answer {
            None => return Step::Waiting,
            Some(Err(e)) => return Step::Done(error(e.to_string())),
            Some(Ok(receipt)) => receipt.clone(),
        };
        log::info!("agent bridge: uploaded a {} for L${}", kind_name(sent.kind), receipt.cost);
        self.agent_bridge.money.spend(receipt.cost);
        let mut m = sent.reply.clone();
        m.insert("item_id", receipt.item.id);
        m.insert("asset_id", receipt.item.asset_id);
        m.insert("cost", receipt.cost);
        m.insert("charged", receipt.cost > 0);
        // the import window knows nothing of this request: its item is ours
        // to add
        self.world.inventory.add_items(vec![receipt.item]);
        Step::Done(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_reads_only_files_beside_it() {
        let dir = std::env::temp_dir().join(format!("borailis-model-{}", Uuid::new_v4()));
        let inside = dir.join("in");
        std::fs::create_dir_all(&inside).expect("folder");
        std::fs::write(dir.join("secret.bin"), [0u8; 4]).expect("outside");
        std::fs::write(inside.join("near.bin"), [0u8; 4]).expect("beside");
        let refused = |uri: &str| {
            let model = inside.join("model.gltf");
            let text = format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"uri":"{uri}","byteLength":4}}]}}"#);
            std::fs::write(&model, text).expect("model");
            scene(&model, 1_000_000).err().is_some_and(|e| e.contains("outside"))
        };
        assert!(refused("../secret.bin"));
        assert!(refused("%2e%2e/secret.bin"));
        assert!(!refused("near.bin"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("secret.bin"), inside.join("link.bin")).expect("link");
            assert!(refused("link.bin"));
        }
        // the person's own imports, and the next ones, are held to nothing
        assert!(confined(&dir.join("secret.bin")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_fits_the_inventory() {
        assert_eq!(item_name(None, Path::new("/x/My chair.dae")), "My chair");
        assert_eq!(item_name(Some("a|b\n".into()), Path::new("/x/y")), "a_b");
        let long = item_name(Some("é".repeat(60)), Path::new("/x/y"));
        assert!(long.len() <= 63 && long.chars().all(|c| c == 'é'));
        assert_eq!(item_name(None, Path::new("/")), "upload");
    }

    #[test]
    fn a_picture_becomes_an_asset_of_the_asked_size() {
        let path = std::env::temp_dir().join(format!("borailis-{}.png", Uuid::new_v4()));
        image::RgbaImage::from_pixel(64, 32, image::Rgba([200, 20, 20, 255]))
            .save(&path)
            .expect("picture");
        let options = import_texture::Options {
            max_width: 32,
            max_height: 32,
            ..Default::default()
        };
        let made = encode(&path, Kind::Texture, options, 30);
        let _ = std::fs::remove_file(&path);
        let Ok(Ready::Asset { data, size: Some((w, h)) }) = made else {
            panic!("not encoded");
        };
        assert!(!data.is_empty() && w <= 32 && h <= 32);
    }
}
