//! Money, building, uploads and the window: `IbashoBuild`, the edit
//! selection and buying of `IbashoObjects`, `IbashoAgent`'s balance, pay,
//! upload, uploadMesh, spectator and renderUI, the balance `UI getValue`
//! reads, and `LLViewerControl toggle`.

use super::*;
use std::path::PathBuf;

/// The balance's place in a stock viewer's window, which Ibasho reads.
pub const BALANCE_PATH: &str = "/main_view/menu_stack/status_bar_container/status/balance_bg/balance";
/// The most objects one building op works on.
pub const MAX_BUILD_IDS: usize = 254;
/// The largest amount a payment or a price may name.
const MAX_AMOUNT: f64 = i32::MAX as f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Box,
    Cylinder,
    Prism,
    Sphere,
    Torus,
    Tube,
    Ring,
    Cone,
    Pyramid,
}

const SHAPES: &[(&str, Shape)] = &[
    ("box", Shape::Box),
    ("cylinder", Shape::Cylinder),
    ("prism", Shape::Prism),
    ("sphere", Shape::Sphere),
    ("torus", Shape::Torus),
    ("tube", Shape::Tube),
    ("ring", Shape::Ring),
    ("cone", Shape::Cone),
    ("pyramid", Shape::Pyramid),
];

/// CLICK_ACTION_* by the names Ibasho uses.
const CLICK_ACTIONS: &[(&str, u8)] = &[
    ("touch", 0),
    ("sit", 1),
    ("buy", 2),
    ("pay", 3),
    ("open", 4),
    ("play", 5),
    ("open_media", 6),
    ("zoom", 7),
    ("disabled", 8),
    ("ignore", 9),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rotation {
    /// x, y, z, w
    Quat([f32; 4]),
    /// degrees
    Euler([f32; 3]),
}

/// The shape's own numbers, as the edit window means them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeChange {
    /// Starts over from this shape.
    pub shape: Option<Shape>,
    pub profile_cut: Option<[f32; 2]>,
    pub path_cut: Option<[f32; 2]>,
    pub hollow: Option<f32>,
    pub twist: Option<[f32; 2]>,
    pub taper: Option<[f32; 2]>,
    pub top_shear: Option<[f32; 2]>,
    pub hole_size: Option<[f32; 2]>,
    pub radius_offset: Option<f32>,
    pub revolutions: Option<f32>,
    pub skew: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceChange {
    /// None: every face.
    pub face: Option<u8>,
    pub color: Option<[f32; 3]>,
    pub alpha: Option<f32>,
    pub texture: Option<Uuid>,
    pub repeats: Option<[f32; 2]>,
    pub glow: Option<f32>,
    pub fullbright: Option<bool>,
    pub shiny: Option<u8>,
}

/// The next owner's rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextPerms {
    pub modify: bool,
    pub copy: bool,
    pub transfer: bool,
}

/// `modify`'s keys; `create`, `duplicate` and `rez` take them too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub pos: Option<[f32; 3]>,
    pub local_pos: Option<[f32; 3]>,
    pub rot: Option<Rotation>,
    pub local_rot: Option<Rotation>,
    pub scale: Option<[f32; 3]>,
    pub shape: ShapeChange,
    pub faces: FaceChange,
    pub name: Option<String>,
    pub desc: Option<String>,
    pub phantom: Option<bool>,
    pub physics: Option<bool>,
    pub temp: Option<bool>,
    pub click_action: Option<u8>,
    /// Sale type (0 = not for sale, 1 original, 2 copy, 3 contents) and price.
    pub sale: Option<(u8, i32)>,
    pub next_perms: Option<NextPerms>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UploadArgs {
    pub path: PathBuf,
    pub name: Option<String>,
    pub desc: String,
    pub folder: Option<Uuid>,
    pub next_perms: Option<NextPerms>,
    pub max_size: u32,
    pub lossless: bool,
    pub max_cost: Option<i32>,
    pub quote: bool,
    pub timeout: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeshArgs {
    pub path: PathBuf,
    /// Files for the medium, low and lowest levels, then for physics.
    pub levels: [Option<PathBuf>; 4],
    pub name: Option<String>,
    pub folder: Option<Uuid>,
    pub scale: f32,
    pub textures: bool,
    pub max_cost: Option<i32>,
    pub quote: bool,
    pub timeout: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MakeOp {
    Balance,
    /// `UI getValue` of [`BALANCE_PATH`].
    BalanceText,
    Pay {
        to: Uuid,
        amount: i32,
        desc: String,
    },
    Buy {
        id: Uuid,
        price: i32,
    },
    Request(Vec<Uuid>),
    Select {
        ids: Vec<Uuid>,
        add: bool,
    },
    /// None: everything.
    Deselect(Option<Vec<Uuid>>),
    Selection,
    Create {
        shape: Shape,
        change: Box<Change>,
    },
    Modify {
        ids: Vec<Uuid>,
        change: Box<Change>,
    },
    Duplicate {
        id: Uuid,
        offset: [f32; 3],
        change: Box<Change>,
    },
    Rez {
        item: Uuid,
        change: Box<Change>,
    },
    Link(Vec<Uuid>),
    Unlink(Vec<Uuid>),
    Take {
        ids: Vec<Uuid>,
        copy: bool,
        folder: Option<Uuid>,
    },
    Delete(Vec<Uuid>),
    Return(Vec<Uuid>),
    Upload(Box<UploadArgs>),
    UploadMesh(Box<MeshArgs>),
    /// None: only asked.
    Spectator(Option<bool>),
    RenderUi(Option<bool>),
    Toggle {
        key: String,
    },
}

impl MakeOp {
    /// The files the op reads: each must lie in the upload sandbox.
    pub fn files(&mut self) -> Vec<&mut PathBuf> {
        match self {
            MakeOp::Upload(a) => vec![&mut a.path],
            MakeOp::UploadMesh(a) => std::iter::once(&mut a.path).chain(a.levels.iter_mut().flatten()).collect(),
            _ => Vec::new(),
        }
    }
}

pub(super) fn parse(pump: &str, op: &str, a: &Llsd) -> Option<ArgResult<MakeOp>> {
    let ids = |key| build_ids(a, key);
    Some(match (pump, op) {
        ("IbashoAgent", "balance") => Ok(MakeOp::Balance),
        ("IbashoAgent", "pay") => pay(a),
        ("IbashoAgent", "upload") => upload(a).map(|u| MakeOp::Upload(Box::new(u))),
        ("IbashoAgent", "uploadMesh") => upload_mesh(a).map(|u| MakeOp::UploadMesh(Box::new(u))),
        ("IbashoAgent", "spectator") => maybe_flag(a, "on").map(MakeOp::Spectator),
        ("IbashoAgent", "renderUI") => maybe_flag(a, "visible").map(MakeOp::RenderUi),
        ("UI", "getValue") => match a.get("path") {
            Llsd::String(p) if p == BALANCE_PATH => Ok(MakeOp::BalanceText),
            _ => Err(format!("only the balance ({BALANCE_PATH}) is read this way")),
        },
        ("LLViewerControl", "toggle") => setting_key(a).map(|key| MakeOp::Toggle { key }),
        ("IbashoObjects", "request") => uuids(a, "ids").map(MakeOp::Request),
        ("IbashoObjects", "select") => ids("ids").and_then(|ids| {
            Ok(MakeOp::Select {
                ids,
                add: flag(a, "add", false)?,
            })
        }),
        ("IbashoObjects", "deselect") if a.get("ids").is_undef() => Ok(MakeOp::Deselect(None)),
        ("IbashoObjects", "deselect") => ids("ids").map(|i| MakeOp::Deselect(Some(i))),
        ("IbashoObjects", "selection") => Ok(MakeOp::Selection),
        ("IbashoObjects", "buy") => uuid(a, "id").and_then(|id| {
            Ok(MakeOp::Buy {
                id,
                price: amount(a.get("price"), "price", 0)?,
            })
        }),
        ("IbashoBuild", "create") => create(a),
        ("IbashoBuild", "modify") => modify(a),
        ("IbashoBuild", "duplicate") => uuid(a, "id").and_then(|id| {
            Ok(MakeOp::Duplicate {
                id,
                offset: maybe(a, "offset", vec3)?.unwrap_or([0.0, 0.0, 0.5]),
                change: Box::new(change(a)?),
            })
        }),
        ("IbashoBuild", "rez") => uuid(a, "item_id").and_then(|item| {
            Ok(MakeOp::Rez {
                item,
                change: Box::new(change(a)?),
            })
        }),
        ("IbashoBuild", "link") => ids("ids").and_then(|ids| {
            if ids.len() < 2 {
                return Err("ids must hold two objects or more; the first becomes the root".into());
            }
            Ok(MakeOp::Link(ids))
        }),
        ("IbashoBuild", "unlink") => ids("ids").map(MakeOp::Unlink),
        ("IbashoBuild", "take") => ids("ids").and_then(|ids| {
            Ok(MakeOp::Take {
                ids,
                copy: flag(a, "copy", false)?,
                folder: maybe(a, "folder_id", uuid)?,
            })
        }),
        ("IbashoBuild", "delete") => ids("ids").map(MakeOp::Delete),
        ("IbashoBuild", "returnObjects") => ids("ids").map(MakeOp::Return),
        _ => return None,
    })
}

/// An argument read by `read` when it is there.
fn maybe<T>(a: &Llsd, key: &str, read: impl Fn(&Llsd, &str) -> ArgResult<T>) -> ArgResult<Option<T>> {
    if a.get(key).is_undef() { Ok(None) } else { read(a, key).map(Some) }
}

fn maybe_flag(a: &Llsd, key: &str) -> ArgResult<Option<bool>> {
    maybe(a, key, |a, key| flag(a, key, false))
}

/// Object ids, each once, in the order given.
fn build_ids(a: &Llsd, key: &str) -> ArgResult<Vec<Uuid>> {
    let mut ids = uuids(a, key)?;
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(*id));
    if ids.len() > MAX_BUILD_IDS {
        return Err(format!("{key} may hold {MAX_BUILD_IDS} objects at most"));
    }
    Ok(ids)
}

/// A whole number of L$, at least `min`.
fn amount(v: &Llsd, key: &str, min: i32) -> ArgResult<i32> {
    let n = match v {
        Llsd::Integer(i) => *i as f64,
        Llsd::Real(r) => *r,
        Llsd::Undef => return Err(format!("{key} is needed")),
        _ => return Err(format!("{key} must be a whole number of L$")),
    };
    if !n.is_finite() || n.fract() != 0.0 || n < min as f64 || n > MAX_AMOUNT {
        return Err(format!("{key} must be a whole number of L$, {min} or more"));
    }
    Ok(n as i32)
}

fn pay(a: &Llsd) -> ArgResult<MakeOp> {
    Ok(MakeOp::Pay {
        to: uuid(a, "to")?,
        amount: amount(a.get("amount"), "amount", 1)?,
        desc: optional(a, "desc", 127)?.unwrap_or_default(),
    })
}

fn named<T: Copy>(names: &[(&str, T)], a: &Llsd, key: &str) -> ArgResult<T> {
    let given = text(a, key, 64)?;
    names
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(given.trim()))
        .map(|(_, v)| *v)
        .ok_or_else(|| {
            let all: Vec<&str> = names.iter().map(|(n, _)| *n).collect();
            format!("{key} must be one of: {}", all.join(" "))
        })
}

fn create(a: &Llsd) -> ArgResult<MakeOp> {
    let mut change = change(a)?;
    if change.local_pos.is_some() || change.local_rot.is_some() {
        return Err("local_pos and local_rot are for a linkset's children".into());
    }
    // the new prim is made with its shape
    let shape = change.shape.shape.take().unwrap_or(Shape::Box);
    Ok(MakeOp::Create {
        shape,
        change: Box::new(change),
    })
}

fn modify(a: &Llsd) -> ArgResult<MakeOp> {
    let ids = if a.has("ids") { build_ids(a, "ids")? } else { vec![uuid(a, "id")?] };
    let change = change(a)?;
    if change == Change::default() {
        return Err("nothing to change: give pos, rot, scale, shape, color, texture, name, ...".into());
    }
    Ok(MakeOp::Modify {
        ids,
        change: Box::new(change),
    })
}

/// N numbers, within `min`..`max`; one number stands for all of them.
fn numbers<const N: usize>(a: &Llsd, key: &str, min: f32, max: f32) -> ArgResult<[f32; N]> {
    let shape = || format!("{key} must be {N} numbers from {min} to {max}");
    let list = match a.get(key) {
        Llsd::Array(v) if v.len() == N => v.clone(),
        v @ (Llsd::Integer(_) | Llsd::Real(_)) => vec![v.clone(); N],
        _ => return Err(shape()),
    };
    let mut out = [0.0; N];
    for (slot, v) in out.iter_mut().zip(list) {
        let mut m = Llsd::new_map();
        m.insert("n", v);
        let n = num(&m, "n").map_err(|_| shape())?;
        if n < min || n > max {
            return Err(shape());
        }
        *slot = n;
    }
    Ok(out)
}

fn rotation(a: &Llsd, quat: &str, euler: &str) -> ArgResult<Option<Rotation>> {
    if let Some(q) = maybe(a, quat, |a, k| numbers::<4>(a, k, -1.01, 1.01))? {
        let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
        if length < 0.5 {
            return Err(format!("{quat} must be a rotation [x, y, z, w]"));
        }
        return Ok(Some(Rotation::Quat(q.map(|c| c / length))));
    }
    Ok(maybe(a, euler, vec3)?.map(Rotation::Euler))
}

fn sale(a: &Llsd) -> ArgResult<Option<(u8, i32)>> {
    match a.get("sale") {
        Llsd::Undef => Ok(None),
        Llsd::Boolean(false) => Ok(Some((0, 0))),
        s @ Llsd::Map(_) => {
            let kind = named(&[("original", 1u8), ("copy", 2), ("contents", 3)], s, "type")?;
            Ok(Some((kind, amount(s.get("price"), "sale price", 0)?)))
        }
        _ => Err("sale must be false, or {type: original|copy|contents, price}".into()),
    }
}

/// "MC" = modify and copy, no transfer. An item that may be neither copied
/// nor transferred isn't allowed: no copy means transfer, as in the edit
/// window.
fn next_perms(a: &Llsd, key: &str) -> ArgResult<Option<NextPerms>> {
    let Some(letters) = optional(a, key, 16)? else {
        return Ok(None);
    };
    let letters = letters.to_ascii_uppercase();
    if letters.chars().any(|c| !matches!(c, 'M' | 'C' | 'T')) {
        return Err(format!("{key} takes the letters M (modify), C (copy) and T (transfer)"));
    }
    let copy = letters.contains('C');
    Ok(Some(NextPerms {
        modify: letters.contains('M'),
        copy,
        transfer: letters.contains('T') || !copy,
    }))
}

fn change(a: &Llsd) -> ArgResult<Change> {
    let pair = |key, min, max| maybe(a, key, |a, k| numbers::<2>(a, k, min, max));
    let one = |key, min, max| maybe(a, key, |a, k| num_or(a, k, 0.0, min, max));
    let mut color = None;
    let mut alpha = one("alpha", 0.0, 1.0)?;
    match a.get("color") {
        Llsd::Undef => {}
        Llsd::Array(v) if v.len() == 4 => {
            let c = numbers::<4>(a, "color", 0.0, 1.0)?;
            color = Some([c[0], c[1], c[2]]);
            alpha = alpha.or(Some(c[3]));
        }
        _ => color = Some(numbers::<3>(a, "color", 0.0, 1.0)?),
    }
    Ok(Change {
        pos: maybe(a, "pos", vec3)?,
        local_pos: maybe(a, "local_pos", vec3)?,
        rot: rotation(a, "rot", "rot_euler")?,
        local_rot: rotation(a, "local_rot", "local_rot_euler")?,
        scale: maybe(a, "scale", |a, k| numbers::<3>(a, k, 0.001, 256.0))?,
        shape: ShapeChange {
            shape: maybe(a, "shape", |a, k| named(SHAPES, a, k))?,
            profile_cut: pair("profile_cut", 0.0, 1.0)?,
            path_cut: pair("path_cut", 0.0, 1.0)?,
            hollow: one("hollow", 0.0, 0.99)?,
            twist: pair("twist", -1.0, 1.0)?,
            taper: pair("taper", -1.0, 1.0)?,
            top_shear: pair("top_shear", -0.5, 0.5)?,
            hole_size: pair("hole_size", 0.0, 2.0)?,
            radius_offset: one("radius_offset", -1.0, 1.0)?,
            revolutions: one("revolutions", 1.0, 4.0)?,
            skew: one("skew", -0.95, 0.95)?,
        },
        faces: FaceChange {
            face: match maybe(a, "face", num)? {
                // -1 is LSL's ALL_SIDES
                None | Some(-1.0) => None,
                Some(f) if f.fract() == 0.0 && (0.0..64.0).contains(&f) => Some(f as u8),
                Some(_) => return Err("face must be a face's number".into()),
            },
            color,
            alpha,
            texture: maybe(a, "texture", uuid)?,
            repeats: pair("repeats", -100.0, 100.0)?,
            glow: one("glow", 0.0, 1.0)?,
            fullbright: maybe_flag(a, "fullbright")?,
            shiny: match one("shiny", 0.0, 3.0)? {
                Some(s) if s.fract() != 0.0 => return Err("shiny must be 0, 1, 2 or 3".into()),
                s => s.map(|s| s as u8),
            },
        },
        name: optional(a, "name", 63)?,
        desc: optional(a, "desc", 127)?,
        phantom: maybe_flag(a, "phantom")?,
        physics: maybe_flag(a, "physics")?,
        temp: maybe_flag(a, "temp")?,
        click_action: maybe(a, "click_action", |a, k| named(CLICK_ACTIONS, a, k))?,
        sale: sale(a)?,
        next_perms: next_perms(a, "next_perms")?,
    })
}

fn path(a: &Llsd, key: &str) -> ArgResult<PathBuf> {
    text(a, key, 4096).map(PathBuf::from)
}

/// `max_cost`: a negative one counts as 0.
fn max_cost(a: &Llsd) -> ArgResult<Option<i32>> {
    Ok(maybe(a, "max_cost", num)?.map(|n| n.max(0.0).floor() as i32))
}

fn upload(a: &Llsd) -> ArgResult<UploadArgs> {
    let max_size = num_or(a, "max_size", 1024.0, 1.0, 2048.0)? as u32;
    Ok(UploadArgs {
        path: path(a, "path")?,
        name: optional(a, "name", 63)?.filter(|n| !n.trim().is_empty()),
        desc: optional(a, "desc", 127)?.unwrap_or_default(),
        folder: maybe(a, "folder_id", uuid)?,
        next_perms: next_perms(a, "next_perms")?,
        max_size,
        lossless: flag(a, "lossless", false)?,
        max_cost: max_cost(a)?,
        quote: flag(a, "quote", false)?,
        timeout: timeout(a, 120.0)?,
    })
}

fn upload_mesh(a: &Llsd) -> ArgResult<MeshArgs> {
    Ok(MeshArgs {
        path: path(a, "path")?,
        levels: [
            maybe(a, "lod_med", path)?,
            maybe(a, "lod_low", path)?,
            maybe(a, "lod_lowest", path)?,
            maybe(a, "physics", path)?,
        ],
        name: optional(a, "name", 63)?.filter(|n| !n.trim().is_empty()),
        folder: maybe(a, "folder_id", uuid)?,
        scale: num_or(a, "scale", 1.0, 0.01, 64.0)?,
        textures: flag(a, "textures", false)?,
        max_cost: max_cost(a)?,
        quote: flag(a, "quote", false)?,
        timeout: timeout(a, 180.0)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, Llsd)]) -> Llsd {
        let mut m = Llsd::new_map();
        for (k, v) in pairs {
            m.insert(*k, v.clone());
        }
        m
    }

    fn reals(v: &[f64]) -> Llsd {
        Llsd::Array(v.iter().map(|n| Llsd::Real(*n)).collect())
    }

    fn run(pump: &str, op: &str, a: &[(&str, Llsd)]) -> ArgResult<MakeOp> {
        parse(pump, op, &map(a)).expect("known op")
    }

    #[test]
    fn amounts_are_whole_and_positive() {
        let to = Llsd::Uuid(Uuid::new_v4());
        let pay = |n: Llsd| run("IbashoAgent", "pay", &[("to", to.clone()), ("amount", n)]);
        assert!(matches!(pay(Llsd::Integer(5)), Ok(MakeOp::Pay { amount: 5, .. })));
        for bad in [
            Llsd::Integer(0),
            Llsd::Integer(-5),
            Llsd::Real(1.5),
            Llsd::Real(f64::NAN),
            Llsd::Real(1e12),
            Llsd::from("5"),
            Llsd::Undef,
        ] {
            assert!(pay(bad.clone()).is_err(), "{bad:?}");
        }
        // a freebie is bought at 0
        let buy = run("IbashoObjects", "buy", &[("id", to.clone()), ("price", Llsd::Integer(0))]);
        assert!(matches!(buy, Ok(MakeOp::Buy { price: 0, .. })));
        assert!(run("IbashoObjects", "buy", &[("id", to)]).is_err());
    }

    #[test]
    fn a_change_reads_ibashos_keys() {
        let id = Llsd::Uuid(Uuid::new_v4());
        let sale = map(&[("type", Llsd::from("copy")), ("price", Llsd::Integer(10))]);
        let Ok(MakeOp::Modify { change: c, .. }) = run(
            "IbashoBuild",
            "modify",
            &[
                ("id", id),
                ("rot_euler", reals(&[0.0, 0.0, 90.0])),
                ("color", reals(&[1.0, 0.5, 0.0, 0.25])),
                ("hollow", Llsd::Real(0.5)),
                ("twist", reals(&[0.0, 0.5])),
                ("click_action", Llsd::from("sit")),
                ("sale", sale),
                ("next_perms", Llsd::from("M")),
                ("face", Llsd::Integer(-1)),
            ],
        ) else {
            panic!("refused");
        };
        assert_eq!(c.rot, Some(Rotation::Euler([0.0, 0.0, 90.0])));
        assert_eq!((c.faces.color, c.faces.alpha), (Some([1.0, 0.5, 0.0]), Some(0.25)));
        assert_eq!(c.faces.face, None);
        assert_eq!((c.shape.hollow, c.shape.twist), (Some(0.5), Some([0.0, 0.5])));
        assert_eq!((c.click_action, c.sale), (Some(1), Some((2, 10))));
        // no copy: it must be transferable
        let perms = NextPerms {
            modify: true,
            copy: false,
            transfer: true,
        };
        assert_eq!(c.next_perms, Some(perms));
    }

    #[test]
    fn an_empty_or_wrong_change_is_refused() {
        let id = ("id", Llsd::Uuid(Uuid::new_v4()));
        for bad in [
            vec![id.clone()],
            vec![id.clone(), ("shape", Llsd::from("banana"))],
            vec![id.clone(), ("scale", reals(&[1.0, 1.0]))],
            vec![id.clone(), ("scale", reals(&[0.0, 1.0, 1.0]))],
            vec![id.clone(), ("rot", reals(&[0.0, 0.0, 0.0, 0.0]))],
            vec![id.clone(), ("shiny", Llsd::Real(1.5))],
            vec![id.clone(), ("next_perms", Llsd::from("MCX"))],
            vec![id, ("sale", Llsd::Boolean(true))],
        ] {
            assert!(run("IbashoBuild", "modify", &bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn create_takes_its_shape_out_and_ids_count_once() {
        let made = run("IbashoBuild", "create", &[("shape", Llsd::from("Sphere"))]);
        assert!(matches!(made, Ok(MakeOp::Create { shape: Shape::Sphere, change }) if *change == Change::default()));
        let id = Llsd::Uuid(Uuid::new_v4());
        let twice = Llsd::Array(vec![id.clone(), id]);
        assert!(run("IbashoBuild", "link", &[("ids", twice.clone())]).is_err());
        assert!(matches!(run("IbashoBuild", "delete", &[("ids", twice)]), Ok(MakeOp::Delete(v)) if v.len() == 1));
    }

    #[test]
    fn uploads_name_every_file_they_read() {
        let mut op = run(
            "IbashoAgent",
            "uploadMesh",
            &[("path", Llsd::from("/a/x.dae")), ("physics", Llsd::from("/a/p.dae"))],
        )
        .expect("parsed");
        assert_eq!(op.files().len(), 2);
        let quoted = run(
            "IbashoAgent",
            "upload",
            &[("path", Llsd::from("/a/x.png")), ("max_cost", Llsd::Integer(-3))],
        );
        assert!(matches!(quoted, Ok(MakeOp::Upload(a)) if a.max_cost == Some(0) && !a.quote));
    }

    #[test]
    fn only_the_balance_is_read_from_the_window() {
        assert_eq!(
            run("UI", "getValue", &[("path", Llsd::from(BALANCE_PATH))]),
            Ok(MakeOp::BalanceText)
        );
        assert!(run("UI", "getValue", &[("path", Llsd::from("/main_view/x"))]).is_err());
    }
}
