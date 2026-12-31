//! Reads the bodies out of a STEP file: AP203, AP214 and AP242, with their faces, edges and names, in
//! centimetres and placed as the file has them.
//!
//! What is in a file says which of its parts are placed in which others by naming shapes, not
//! products, so this follows the shapes. A product only gives its name.

#[cfg(test)]
mod tests;
pub mod text;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::FRAC_PI_2;

use crate::math::{Frame, V3, v2, v3};
use crate::nurbs::NurbsCurve;
use crate::plain::{self, normals, plain};
use crate::solid::{KernelError, Result};
use crate::surface::Surface;
use crate::trim::{Outline, Patch, Path, Rim};
use text::{Record, Text, Value, broken};

/// The most faces and the most placed parts of one file.
const FACES: usize = 20_000;
const PLACED: usize = 20_000;
/// The most that the free-form edges of one file take, also of a body that is placed again and again, and
/// what one of them does.
const PIECES: usize = 1 << 23;
const PIECES_OF_ONE: usize = 1 << 18;
const DEGREE: usize = 24;
/// The longest name, in letters.
const NAME: usize = 1000;
/// The most that is told of what was left out.
const TOLD: usize = 100;
/// The largest number a file may have for a length, in centimetres: ten kilometres.
const FAR: f64 = 1e6;

/// A body by the name the file has for it, which may be empty.
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    pub outline: Outline,
}

/// What a file says of a part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Product {
    pub number: String,
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct Import {
    /// The one that all the others are in, or nothing if there is no such one.
    pub product: Product,
    pub bodies: Vec<Part>,
    /// What is not among the bodies, each by the name of its part and why, in words.
    pub left_out: Vec<String>,
    /// Whom the file says it is from.
    pub author: String,
}

/// Whom a file says it is from.
fn author(text: &Text) -> String {
    // After the name of the file and its time: the author, the organisation, the programs and the one
    // who authorised it.
    let all = text.header("FILE_NAME");
    all.iter().skip(2).filter(|t| !t.trim().is_empty()).cloned().collect::<Vec<_>>().join(", ")
}

/// Reads a whole file.
pub fn read(bytes: &[u8]) -> Result<Import> {
    let text = Text::new(bytes)?;
    let mut reader = Reader::new(&text)?;
    let bodies = reader.bodies()?;
    if reader.odd.values().sum::<usize>() > 0 {
        let list: Vec<String> = reader.odd.iter().map(|(kind, n)| format!("{n} {kind}")).collect();
        let count: usize = reader.odd.values().sum();
        return Err(KernelError::Unsupported(format!(
            "A STEP file with faces that are not flat, cylindrical, conical, spherical or toroidal ({count} of its {}: {})",
            reader.faces,
            list.join(", "),
        )));
    }
    let left_out = reader.left_out()?;
    if bodies.is_empty() {
        return Err(KernelError::Impossible(if left_out.is_empty() {
            "There is no solid body in it.".into()
        } else {
            format!("There is no solid body in it that can be imported. What there is: {}.", left_out.join("; "))
        }));
    }
    Ok(Import { product: reader.top, bodies, left_out, author: author(&text) })
}

/// How long a unit of a file is in centimetres, and how wide one of its angles in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Units {
    length: f64,
    angle: f64,
}

/// What a face lies on.
enum Form {
    /// With whether its normal is the one the file means.
    Plain(Surface, bool),
    /// Anything else, in words. Free-form surfaces get their place here.
    Other(&'static str),
}

struct Reader<'a> {
    text: &'a Text<'a>,
    /// All the shapes there are, and what each is measured in once that was asked for. One that has all the
    /// places of an assembly in it is too long to read again for each of them.
    all: HashSet<u64>,
    units: RefCell<HashMap<u64, Units>>,
    /// Shapes that are one: the numbers of the representations, each with the first of them.
    same: HashMap<u64, u64>,
    /// The shapes placed in each: which, and where.
    children: BTreeMap<u64, Vec<(u64, Frame)>>,
    /// The shapes that are of a product.
    products: BTreeSet<u64>,
    /// The product each shape is of.
    named: HashMap<u64, Product>,
    /// The shapes of each definition of a product.
    shapes: HashMap<u64, Vec<u64>>,
    /// The uses of a part in an assembly that say where it is.
    settled: BTreeSet<u64>,
    /// How often one shape is placed in another by something that names no such use.
    loose: HashMap<(u64, u64), usize>,
    /// What is left out: the name of the part, why, and how often.
    missing: BTreeMap<(String, String), usize>,
    /// The items that are in a part, imported or left out.
    met: BTreeSet<u64>,
    top: Product,
    /// The bodies read so far, by their record: one can be in shapes with other units.
    read: HashMap<u64, Vec<(Units, Part)>>,
    faces: usize,
    pieces: usize,
    placed: usize,
    odd: BTreeMap<&'static str, usize>,
}

fn find(same: &HashMap<u64, u64>, mut id: u64) -> u64 {
    while let Some(next) = same.get(&id).filter(|n| **n != id) {
        id = *next;
    }
    id
}

const SHAPES: [&str; 11] = [
    "SHAPE_REPRESENTATION",
    "ADVANCED_BREP_SHAPE_REPRESENTATION",
    "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
    "FACETED_BREP_SHAPE_REPRESENTATION",
    "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION",
    "SHAPE_REPRESENTATION_WITH_PARAMETERS",
    "CSG_SHAPE_REPRESENTATION",
    "TESSELLATED_SHAPE_REPRESENTATION",
    "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION",
    "SHELL_BASED_WIREFRAME_SHAPE_REPRESENTATION",
    "EDGE_BASED_WIREFRAME_SHAPE_REPRESENTATION",
];

const NO_SHAPE: &str = "no shape in the file";
const NO_PLACE: &str = "no place in its assembly";
const NO_PART: &str = "a solid that is in no part of the file";

/// What a shape can have in it that is no solid told by its faces.
const OTHER: [(&str, &str); 28] = [
    ("SHELL_BASED_SURFACE_MODEL", SURFACES),
    ("FACE_BASED_SURFACE_MODEL", SURFACES),
    ("GEOMETRIC_SET", "loose curves and surfaces"),
    ("GEOMETRIC_CURVE_SET", CURVES),
    ("SHELL_BASED_WIREFRAME_MODEL", CURVES),
    ("EDGE_BASED_WIREFRAME_MODEL", CURVES),
    ("FACETED_BREP", "bodies of plain facets"),
    ("TESSELLATED_SOLID", MESHES),
    ("TESSELLATED_SHELL", MESHES),
    ("TRIANGULATED_FACE_SET", MESHES),
    ("COMPLEX_TRIANGULATED_FACE_SET", MESHES),
    ("CSG_SOLID", RECIPES),
    ("BOOLEAN_RESULT", RECIPES),
    ("BLOCK", RECIPES),
    ("RIGHT_ANGULAR_WEDGE", RECIPES),
    ("RIGHT_CIRCULAR_CYLINDER", RECIPES),
    ("RIGHT_CIRCULAR_CONE", RECIPES),
    ("SPHERE", RECIPES),
    ("TORUS", RECIPES),
    ("EXTRUDED_AREA_SOLID", RECIPES),
    ("REVOLVED_AREA_SOLID", RECIPES),
    ("EXTRUDED_FACE_SOLID", RECIPES),
    ("REVOLVED_FACE_SOLID", RECIPES),
    ("SWEPT_DISK_SOLID", RECIPES),
    ("SOLID_REPLICA", RECIPES),
    ("HALF_SPACE_SOLID", RECIPES),
    ("ELLIPSOID", RECIPES),
    ("RECTANGULAR_PYRAMID", RECIPES),
];
/// What is only told as an item of a shape. Elsewhere it is a part of something else: of a solid, or of a
/// letter in a drawing.
const ALONE: [(&str, &str); 7] = [
    ("OPEN_SHELL", SURFACES),
    ("CLOSED_SHELL", SURFACES),
    ("ADVANCED_FACE", SURFACES),
    ("FACE_SURFACE", SURFACES),
    ("ORIENTED_FACE", SURFACES),
    ("TRIANGULATED_SURFACE_SET", MESHES),
    ("COMPLEX_TRIANGULATED_SURFACE_SET", MESHES),
];
/// The types that one of several types at once has beside its own.
const GENERAL: [&str; 4] =
    ["GEOMETRIC_REPRESENTATION_ITEM", "REPRESENTATION_ITEM", "SOLID_MODEL", "TOPOLOGICAL_REPRESENTATION_ITEM"];
/// What is no shape by itself: where something is, and what is drawn with it. All that is in no list is
/// told by the name the file has for it.
const HARMLESS: [&str; 24] = [
    "AXIS2_PLACEMENT_3D",
    "AXIS2_PLACEMENT_2D",
    "AXIS1_PLACEMENT",
    "CARTESIAN_TRANSFORMATION_OPERATOR_3D",
    "CARTESIAN_POINT",
    "VERTEX_POINT",
    "POINT_SET",
    "DIRECTION",
    "VECTOR",
    "PLANE",
    "LINE",
    "CIRCLE",
    "ELLIPSE",
    "HYPERBOLA",
    "PARABOLA",
    "POLYLINE",
    "TRIMMED_CURVE",
    "COMPOSITE_CURVE",
    "SURFACE_CURVE",
    "TESSELLATED_CURVE_SET",
    "TESSELLATED_WIRE",
    "TESSELLATED_POINT_SET",
    "MAPPED_ITEM",
    "DESCRIPTIVE_REPRESENTATION_ITEM",
];
const SURFACES: &str = "surfaces without a volume";
const CURVES: &str = "curves";
const MESHES: &str = "meshes";
const RECIPES: &str = "solids told by how they are made, not by their faces";

const SOLIDS: [&str; 2] = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS"];

impl<'a> Reader<'a> {
    fn new(text: &'a Text<'a>) -> Result<Reader<'a>> {
        let mut out = Reader {
            text,
            all: SHAPES.iter().flat_map(|kind| text.all(kind)).copied().collect(),
            units: RefCell::default(),
            same: HashMap::new(),
            children: BTreeMap::new(),
            products: BTreeSet::new(),
            named: HashMap::new(),
            shapes: HashMap::new(),
            settled: BTreeSet::new(),
            loose: HashMap::new(),
            missing: BTreeMap::new(),
            met: BTreeSet::new(),
            top: Product::default(),
            read: HashMap::new(),
            faces: 0,
            pieces: 0,
            placed: 0,
            odd: BTreeMap::new(),
        };
        out.link()?;
        Ok(out)
    }

    fn get(&self, id: u64) -> Result<Record> {
        self.text.get(id)
    }

    /// Finds which shapes are placed in which.
    fn link(&mut self) -> Result<()> {
        // What each product's shape is. One that says nothing useful is passed over: files are full of
        // properties told in the same way.
        for &id in self.text.all("SHAPE_DEFINITION_REPRESENTATION") {
            let record = self.get(id)?;
            let (Ok(holder), Ok(shape)) = (record.id(0), record.id(1)) else { continue };
            let Ok(definition) = self.get(holder)?.id(2) else { continue };
            if !self.get(definition)?.kind().starts_with("PRODUCT_DEFINITION") {
                continue;
            }
            self.shapes.entry(definition).or_default().push(shape);
            self.products.insert(shape);
            if let Some(product) = self.product(definition)? {
                self.named.insert(shape, product);
            }
        }
        // Which of the two shapes of a placement is placed in the other: the assembly says so.
        let mut uses: HashMap<u64, (u64, u64)> = HashMap::new();
        for &id in self.text.all("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
            let record = self.get(id)?;
            let (Ok(link), Ok(holder)) = (record.id(0), record.id(1)) else { continue };
            let Ok(used) = self.get(holder)?.id(2) else { continue };
            let used = self.get(used)?;
            if used.kind() == "NEXT_ASSEMBLY_USAGE_OCCURRENCE"
                && let Ok(parent) = used.id(3)
            {
                uses.insert(link, (used.id, parent));
            }
        }
        // Two shapes that are related are one, unless that says where a part is: at the same place then.
        let mut there = Vec::new();
        for &id in self.text.all("SHAPE_REPRESENTATION_RELATIONSHIP") {
            let record = self.get(id)?;
            if record.is("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                continue;
            }
            let (Ok(a), Ok(b)) = (record.id(2), record.id(3)) else { continue };
            if uses.contains_key(&id) && self.is_shape(a) && self.is_shape(b) {
                there.push((id, [a, b]));
                continue;
            }
            let (a, b) = (find(&self.same, a), find(&self.same, b));
            self.same.insert(a.max(b), a.min(b));
        }
        let turned = |out: &Self, id: u64, [one, other]: [u64; 2]| {
            let of_parent = |shape: u64| {
                let all = uses.get(&id).and_then(|(_, p)| out.shapes.get(p)).into_iter().flatten();
                all.into_iter().any(|s| find(&out.same, *s) == shape)
            };
            of_parent(one) && !of_parent(other)
        };
        for (id, pair) in there {
            let pair = pair.map(|shape| find(&self.same, shape));
            let (parent, child) = if turned(self, id, pair) { (pair[0], pair[1]) } else { (pair[1], pair[0]) };
            if parent != child {
                self.children.entry(parent).or_default().push((child, Frame::WORLD));
            }
            self.settled.extend(uses.get(&id).map(|(used, _)| *used));
        }
        for &id in self.text.all("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
            let record = self.get(id)?;
            let (Some(two), Some([Value::Ref(by), ..])) = (
                record.part("REPRESENTATION_RELATIONSHIP"),
                record.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"),
            ) else {
                return record.wrong();
            };
            let [.., Value::Ref(a), Value::Ref(b)] = two else { return record.wrong() };
            // Drawings and views are placed like this too.
            if ![*a, *b].iter().all(|id| self.is_shape(*id)) {
                continue;
            }
            let [one, other] = [*a, *b].map(|shape| find(&self.same, shape));
            let by = self.get(*by)?;
            if by.kind() != "ITEM_DEFINED_TRANSFORMATION" {
                return Err(KernelError::Unsupported(format!("A part placed by {}", by.kind())));
            }
            let from = self.placement(by.id(2)?, self.units_of(*a)?.length)?;
            let to = self.placement(by.id(3)?, self.units_of(*b)?.length)?;
            let (parent, child, at) = if turned(self, id, [one, other]) {
                (one, other, from.then(&to.inverse()))
            } else {
                (other, one, to.then(&from.inverse()))
            };
            self.children.entry(parent).or_default().push((child, at));
            match uses.get(&id) {
                Some((used, _)) => _ = self.settled.insert(*used),
                None => *self.loose.entry((parent, child)).or_default() += 1,
            }
        }
        Ok(())
    }

    /// The product that a definition is of, by its number if it has no name.
    fn product(&self, definition: u64) -> Result<Option<Product>> {
        let Ok(version) = self.get(definition)?.id(2) else { return Ok(None) };
        let Ok(product) = self.get(version)?.id(2) else { return Ok(None) };
        let product = self.get(product)?;
        let [number, name, description] = [0, 1, 2].map(|i| short(product.text(i)));
        let name = if name.is_empty() { number.clone() } else { name };
        Ok((!name.is_empty()).then_some(Product { number, name, description }))
    }

    /// The bodies of the whole file, where they stand.
    fn bodies(&mut self) -> Result<Vec<Part>> {
        let mut groups: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut order = Vec::new();
        for id in SHAPES.iter().flat_map(|kind| self.text.all(kind)) {
            let root = find(&self.same, *id);
            let group = groups.entry(root).or_default();
            if group.is_empty() {
                order.push(root);
            }
            if !group.contains(id) {
                group.push(*id);
            }
        }
        for shape in self.children.iter().flat_map(|(p, c)| [*p].into_iter().chain(c.iter().map(|(c, _)| *c))) {
            if let std::collections::btree_map::Entry::Vacant(entry) = groups.entry(shape) {
                entry.insert(vec![shape]);
                order.push(shape);
            }
        }
        // From the shapes of products on: views and drawings place the same shapes once more.
        let own: BTreeSet<u64> = self.products.iter().map(|id| find(&self.same, *id)).collect();
        order.sort_unstable();
        let starts: Vec<u64> = order.iter().copied().filter(|s| own.is_empty() || own.contains(s)).collect();
        let (mut inner, mut seen, mut queue) = (BTreeSet::new(), BTreeSet::new(), starts.clone());
        while let Some(shape) = queue.pop() {
            if !seen.insert(shape) {
                continue;
            }
            let mut placed: Vec<u64> =
                self.children.get(&shape).into_iter().flatten().map(|(child, _)| *child).collect();
            for &id in groups.get(&shape).into_iter().flatten() {
                for item in self.shape(id)?.0 {
                    let item = self.get(item)?;
                    if item.kind() == "MAPPED_ITEM"
                        && let Some((mapped, _)) = self.mapped(&item, id)?
                    {
                        *self.loose.entry((shape, mapped)).or_default() += 1;
                        placed.push(mapped);
                    }
                }
            }
            inner.extend(placed.iter().copied());
            queue.extend(placed);
        }
        let roots: Vec<u64> = starts.iter().copied().filter(|shape| !inner.contains(shape)).collect();
        if roots.is_empty() && !starts.is_empty() {
            return broken("Its parts are placed in one another in a circle.");
        }
        if let [root] = roots[..] {
            let mut own = groups.get(&root).into_iter().flatten();
            self.top = own.find_map(|id| self.named.get(id)).cloned().unwrap_or_default();
        }
        let nowhere = self.unplaced(&groups)?;
        let mut out = Vec::new();
        for root in roots.into_iter().filter(|root| !nowhere.contains(root)) {
            self.place(root, &Frame::WORLD, &groups, &mut Vec::new(), &mut out)?;
        }
        Ok(out)
    }

    /// Names the parts of assemblies that have no shape here or no place, and gives the shapes of those.
    fn unplaced(&mut self, groups: &BTreeMap<u64, Vec<u64>>) -> Result<BTreeSet<u64>> {
        let (mut out, mut one) = (BTreeSet::new(), BTreeSet::new());
        for &id in self.text.all("NEXT_ASSEMBLY_USAGE_OCCURRENCE") {
            let used = self.get(id)?;
            let (Ok(parent), Ok(part)) = (used.id(3), used.id(4)) else { continue };
            if self.settled.contains(&id) {
                continue;
            }
            let [around, own] = [parent, part].map(|definition| {
                let all = self.shapes.get(&definition).into_iter().flatten();
                all.map(|shape| find(&self.same, *shape)).collect::<BTreeSet<_>>()
            });
            // An assembly and its part can have one shape. That is the part once.
            if !around.is_disjoint(&own) && one.insert((parent, part)) {
                continue;
            }
            let pairs = around.iter().flat_map(|a| own.iter().map(|b| (*a, *b)));
            let placed = pairs.into_iter().find(|pair| self.loose.get(pair).is_some_and(|n| *n > 0));
            if let Some(n) = placed.and_then(|pair| self.loose.get_mut(&pair)) {
                *n -= 1;
                continue;
            }
            // What is in it is told of by its own name, so nothing in it is told of again.
            let (mut queue, mut seen, mut full) = (own.iter().copied().collect::<Vec<_>>(), BTreeSet::new(), false);
            while let Some(shape) = queue.pop() {
                if !seen.insert(shape) {
                    continue;
                }
                queue.extend(self.children.get(&shape).into_iter().flatten().map(|(child, _)| *child));
                for &id in groups.get(&shape).into_iter().flatten() {
                    for item in self.shape(id)?.0 {
                        let what = self.get(item)?;
                        full |= SOLIDS.contains(&what.kind()) || other(&what).is_some();
                        self.meet(item)?;
                        if what.kind() == "MAPPED_ITEM" {
                            queue.extend(self.mapped(&what, id)?.map(|(mapped, _)| mapped));
                        }
                    }
                }
            }
            let name = self.product(part)?.map(|p| p.name).unwrap_or_default();
            *self.missing.entry((name, if full { NO_PLACE } else { NO_SHAPE }.into())).or_default() += 1;
            out.extend(own.difference(&around));
        }
        Ok(out)
    }

    /// Notes that an item is in a part, with what it is made of if it is a recipe.
    fn meet(&mut self, item: u64) -> Result<()> {
        let mut queue = vec![item];
        while let Some(id) = queue.pop() {
            if !self.met.insert(id) {
                continue;
            }
            let record = self.get(id)?;
            if other(&record).is_some_and(|what| what == RECIPES) {
                let values = record.parts.iter().flat_map(|(_, values)| values);
                queue.extend(values.filter_map(|v| if let Value::Ref(id) = v { Some(*id) } else { None }));
            }
        }
        Ok(())
    }

    /// All that is not among the bodies, in words.
    fn left_out(&mut self) -> Result<Vec<String>> {
        for id in SOLIDS.iter().flat_map(|kind| self.text.all(kind)) {
            if !self.met.contains(id) {
                let name = tidy(self.get(*id)?.text(0));
                *self.missing.entry((name, NO_PART.into())).or_default() += 1;
            }
        }
        for (kind, what) in OTHER {
            if self.text.all(kind).iter().any(|id| !self.met.contains(id)) {
                self.missing.insert((String::new(), what.into()), 1);
            }
        }
        let more = self.missing.len().saturating_sub(TOLD);
        let told = self.missing.iter().take(TOLD).map(|((name, what), times)| {
            let name = match &**name {
                "" if [NO_SHAPE, NO_PLACE].contains(&&**what) => "a part without a name: ".into(),
                "" => String::new(),
                name => format!("{name}: "),
            };
            format!("{name}{what}{}", if *times > 1 { format!(" ({times} times)") } else { String::new() })
        });
        Ok(told.chain((more > 0).then(|| format!("{more} more"))).collect())
    }

    fn place(
        &mut self,
        shape: u64,
        at: &Frame,
        groups: &BTreeMap<u64, Vec<u64>>,
        within: &mut Vec<u64>,
        out: &mut Vec<Part>,
    ) -> Result<()> {
        if within.contains(&shape) {
            return broken("A part of it is placed in itself.");
        }
        self.placed += 1;
        if self.placed > PLACED || within.len() > 60 {
            return Err(KernelError::Unsupported("An assembly of so many parts".into()));
        }
        within.push(shape);
        let own = groups.get(&shape).cloned().unwrap_or_else(|| vec![shape]);
        let name = own.iter().find_map(|id| self.named.get(id)).map(|p| p.name.clone()).unwrap_or_default();
        let children = self.children.get(&shape).cloned().unwrap_or_default();
        let mut empty = children.is_empty() && own.iter().any(|id| self.products.contains(id));
        let mut seen = BTreeSet::new();
        for id in own {
            for item in self.shape(id)?.0 {
                if !seen.insert(item) {
                    continue;
                }
                self.meet(item)?;
                let what = self.get(item)?;
                match what.kind() {
                    kind if SOLIDS.contains(&kind) => {
                        let units = self.units_of(id)?;
                        let same = self.read.get(&item).and_then(|all| all.iter().find(|(own, _)| *own == units));
                        let part = match same {
                            Some((_, part)) => part.clone(),
                            None => {
                                let part = Part { name: tidy(what.text(0)), outline: self.body(&what, units)? };
                                self.read.entry(item).or_default().push((units, part.clone()));
                                part
                            }
                        };
                        let size =
                            |rim: &Rim| if let Path::Spline(s) = &rim.path { s.points.len() * s.degree } else { 1 };
                        self.pieces += part.outline.rims.iter().map(size).sum::<usize>();
                        if self.pieces > PIECES {
                            return Err(KernelError::Unsupported("A STEP file with edges of so many pieces".into()));
                        }
                        self.faces += part.outline.patches.len();
                        if self.faces > FACES {
                            return Err(KernelError::Unsupported(format!("A STEP file of more than {FACES} faces")));
                        }
                        let named = if part.name.is_empty() { name.clone() } else { part.name };
                        out.push(Part { name: named, outline: part.outline.moved(at) });
                        empty = false;
                    }
                    "MAPPED_ITEM" => {
                        if let Some((inner, by)) = self.mapped(&what, id)? {
                            self.place(inner, &at.then(&by), groups, within, out)?;
                            empty = false;
                        }
                    }
                    _ => {
                        if let Some(why) = other(&what) {
                            self.missing.insert((name.clone(), why), 1);
                            empty = false;
                        }
                    }
                }
            }
        }
        if empty {
            *self.missing.entry((name, NO_SHAPE.into())).or_default() += 1;
        }
        for (child, by) in children {
            self.place(child, &at.then(&by), groups, within, out)?;
        }
        within.pop();
        Ok(())
    }

    /// The items of a shape, and what they are measured in.
    fn shape(&self, id: u64) -> Result<(Vec<u64>, u64)> {
        let mut record = self.get(id)?;
        if let Some(i) = record.parts.iter().position(|(name, _)| name == "REPRESENTATION") {
            record.parts.swap(0, i);
        }
        Ok((record.ids(1)?, record.id(2)?))
    }

    fn is_shape(&self, id: u64) -> bool {
        self.all.contains(&id)
    }

    /// The shape that an item places in its own, and where. None for a drawing, or for a shape that has
    /// itself as its origin.
    fn mapped(&self, item: &Record, own: u64) -> Result<Option<(u64, Frame)>> {
        let map = self.get(item.id(1)?)?;
        let inner = map.id(1)?;
        let root = find(&self.same, inner);
        if !self.is_shape(inner) || root == find(&self.same, own) {
            return Ok(None);
        }
        let from = self.placement(map.id(0)?, self.units_of(inner)?.length)?;
        let to = self.placement(item.id(2)?, self.units_of(own)?.length)?;
        Ok(Some((root, to.then(&from.inverse()))))
    }

    // --- units -------------------------------------------------------------------------------------

    fn units_of(&self, shape: u64) -> Result<Units> {
        if let Some(known) = self.units.borrow().get(&shape) {
            return Ok(*known);
        }
        let context = self.get(self.shape(shape)?.1)?;
        let Some([Value::List(units)]) = context.part("GLOBAL_UNIT_ASSIGNED_CONTEXT") else {
            return broken("It does not say which units it is in.");
        };
        let (mut length, mut angle) = (None, None);
        for unit in units {
            let Value::Ref(id) = unit else { return context.wrong() };
            let unit = self.get(*id)?;
            if unit.is("LENGTH_UNIT") {
                length = Some(self.unit(&unit, 0)? * 100.0);
            } else if unit.is("PLANE_ANGLE_UNIT") {
                angle = Some(self.unit(&unit, 0)?);
            }
        }
        let Some(length) = length.filter(|length| *length > 1e-9 && *length < FAR) else {
            return broken("It does not say which units it is in.");
        };
        let units = Units { length, angle: angle.unwrap_or(1.0) };
        self.units.borrow_mut().insert(shape, units);
        Ok(units)
    }

    /// What a unit comes to in metres or radians.
    fn unit(&self, unit: &Record, deep: usize) -> Result<f64> {
        if let Some([prefix, _]) = unit.part("SI_UNIT") {
            let Value::Word(prefix) = prefix else { return Ok(1.0) };
            let powers =
                [("KILO", 1e3), ("HECTO", 1e2), ("DECA", 10.0), ("DECI", 0.1), ("CENTI", 0.01), ("MILLI", 1e-3)];
            let small = [("MICRO", 1e-6), ("NANO", 1e-9), ("MEGA", 1e6)];
            let found = powers.iter().chain(&small).find(|(name, _)| name == prefix);
            return found.map_or_else(|| unit.wrong(), |(_, factor)| Ok(*factor));
        }
        let Some([_, Value::Ref(measure)]) = unit.part("CONVERSION_BASED_UNIT") else { return unit.wrong() };
        let measure = self.get(*measure)?;
        let values = measure.parts.iter().find(|(_, values)| values.len() == 2).map(|(_, values)| values);
        match values.map(Vec::as_slice) {
            Some([value, Value::Ref(of)]) if deep < 5 => match value.number() {
                Some(n) if n > 0.0 => Ok(n * self.unit(&self.get(*of)?, deep + 1)?),
                _ => measure.wrong(),
            },
            _ => measure.wrong(),
        }
    }

    // --- places and curves --------------------------------------------------------------------------

    fn point(&self, id: u64, length: f64) -> Result<V3> {
        let record = self.get(id)?;
        if record.kind() != "CARTESIAN_POINT" {
            return record.wrong();
        }
        match record.numbers(1)?[..] {
            [x, y, z] if [x, y, z].iter().all(|n| (n * length).abs() < FAR) => Ok(v3(x, y, z) * length),
            _ => record.wrong(),
        }
    }

    fn direction(&self, id: u64) -> Result<V3> {
        let record = self.get(id)?;
        match record.numbers(1)?[..] {
            [x, y, z] if record.kind() == "DIRECTION" => {
                let d = v3(x, y, z);
                if d.len() > 1e-9 && d.len() < 1e9 { Ok(d.unit()) } else { record.wrong() }
            }
            _ => record.wrong(),
        }
    }

    fn placement(&self, id: u64, length: f64) -> Result<Frame> {
        let record = self.get(id)?;
        let part = |i: usize| record.id(i).ok().map(|id| self.direction(id)).transpose();
        match record.kind() {
            "AXIS2_PLACEMENT_3D" => {
                let z = part(2)?.unwrap_or(V3::Z);
                let x = part(3)?.unwrap_or(V3::X);
                let x = if x.cross(z).len() > 1e-6 { x } else { z.any_perpendicular() };
                Ok(Frame::new(self.point(record.id(1)?, length)?, z, x))
            }
            "CARTESIAN_TRANSFORMATION_OPERATOR_3D" => {
                // Its name, its description if it has one, two axes, the origin, the scale, the third.
                let from = record.parts[0].1.len().checked_sub(6).map_or_else(|| record.wrong(), Ok)?;
                let scale = record.number(from + 4).unwrap_or(1.0);
                if (scale - 1.0).abs() > 1e-9 {
                    return Err(KernelError::Unsupported("A part placed at another scale".into()));
                }
                let (x, z) = (part(from + 1)?.unwrap_or(V3::X), part(from + 5)?.unwrap_or(V3::Z));
                let frame = Frame::new(self.point(record.id(from + 3)?, length)?, z, x);
                let against = part(from + 2)?.is_some_and(|y| y.dot(frame.y) < 0.0);
                Ok(if against { Frame { y: -frame.y, ..frame } } else { frame })
            }
            _ => record.wrong(),
        }
    }

    fn length(&self, record: &Record, i: usize, units: Units) -> Result<f64> {
        let n = record.number(i)? * units.length;
        if n > 1e-7 && n < FAR { Ok(n) } else { record.wrong() }
    }

    /// The curve of an edge between two points, and whether it runs the way the file means it to.
    fn curve(&self, id: u64, units: Units, ends: Option<[V3; 2]>, deep: usize) -> Result<(Path, bool)> {
        let record = self.get(id)?;
        if deep > 8 {
            return record.wrong();
        }
        match record.kind() {
            "LINE" => Ok((Path::Line, true)),
            "CIRCLE" => {
                let (frame, r) = (self.placement(record.id(1)?, units.length)?, self.length(&record, 2, units)?);
                Ok((Path::Ellipse { frame, major: r, minor: r }, true))
            }
            "ELLIPSE" => {
                let frame = self.placement(record.id(1)?, units.length)?;
                let (major, minor) = (self.length(&record, 2, units)?, self.length(&record, 3, units)?);
                Ok((Path::Ellipse { frame, major, minor }, true))
            }
            // The part between the two points, as the spline of three points that it is.
            "HYPERBOLA" | "PARABOLA" if ends.is_some() => {
                let frame = self.placement(record.id(1)?, units.length)?;
                let a = self.length(&record, 2, units)?;
                let [p, q] = ends.unwrap_or_default().map(|p| frame.flat(p));
                let (corner, weight) = if record.kind() == "HYPERBOLA" {
                    let b = self.length(&record, 3, units)?;
                    let [s, t] = [p, q].map(|p| (p.y / b).asinh());
                    let (middle, half) = (0.5 * (s + t), (0.5 * (t - s)).cosh());
                    (v2(a * middle.cosh(), b * middle.sinh()) * (1.0 / half), half)
                } else {
                    let [s, t] = [p, q].map(|p| p.y / (2.0 * a));
                    (v2(a * s * t, a * (s + t)), 1.0)
                };
                let points = [p, corner, q].map(|p| frame.at(p)).to_vec();
                spline(&record, 2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], (points, vec![1.0, weight, 1.0]))
            }
            // The same curve, told with where it is on each face as well.
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" => self.curve(record.id(1)?, units, ends, deep + 1),
            "TRIMMED_CURVE" => {
                let (path, way) = self.curve(record.id(1)?, units, ends, deep + 1)?;
                Ok((path, way == record.yes(4)?))
            }
            "POLYLINE" if record.list(1)?.len() == 2 => Ok((Path::Line, true)),
            "POLYLINE" => {
                let points = self.points(&record.ids(1)?, None, units, &record)?;
                let ends = (0..points.0.len()).map(|i| i as f64);
                let last = points.0.len().saturating_sub(1) as f64;
                let knots = std::iter::once(0.0).chain(ends).chain([last]).collect();
                spline(&record, 1, knots, points)
            }
            _ if record.parts.iter().any(|(name, _)| is_spline(name, "CURVE")) => {
                let (degree, points, weights) = match record.part("B_SPLINE_CURVE") {
                    Some([degree, points, ..]) if record.parts.len() > 1 => (degree.clone(), points.clone(), true),
                    _ => match &record.parts[0].1[..] {
                        [_, degree, points, ..] => (degree.clone(), points.clone(), false),
                        _ => return record.wrong(),
                    },
                };
                let (Some(degree), Value::List(points)) = (whole(&degree), points) else { return record.wrong() };
                let weights = match record.part("RATIONAL_B_SPLINE_CURVE") {
                    Some([Value::List(list)]) if weights => Some(list.as_slice()),
                    _ => None,
                };
                let points = self.points(&refs(&points, &record)?, weights, units, &record)?;
                let knots = self.knots(&record, "CURVE", 0, degree, points.0.len())?;
                if degree * points.0.len() > PIECES_OF_ONE {
                    return Err(KernelError::Unsupported("An edge of so many pieces".into()));
                }
                spline(&record, degree, knots, points)
            }
            kind => Err(KernelError::Unsupported(format!("An edge along a {}", words(kind)))),
        }
    }

    fn points(
        &self,
        ids: &[u64],
        weights: Option<&[Value]>,
        units: Units,
        record: &Record,
    ) -> Result<(Vec<V3>, Vec<f64>)> {
        if weights.is_some_and(|w| w.len() != ids.len()) {
            return record.wrong();
        }
        let weight = |i: usize| match weights {
            Some(list) => list[i].number().map_or_else(|| record.wrong(), Ok),
            None => Ok(1.0),
        };
        ids.iter().enumerate().map(|(i, id)| Ok((self.point(*id, units.length)?, weight(i)?))).collect()
    }

    /// The knots of a B-spline, each as often as it counts. `way` is 0, or 1 for the second direction of
    /// a surface.
    fn knots(&self, record: &Record, of: &str, way: usize, degree: usize, count: usize) -> Result<Vec<f64>> {
        let named = format!("B_SPLINE_{of}_WITH_KNOTS");
        let ways = if of == "CURVE" { 1 } else { 2 };
        // Before anything is made that is as long as the file says.
        if degree > DEGREE || count <= degree {
            return record.wrong();
        }
        let all = count + degree + 1;
        if let Some(values) = record.part(&named) {
            // Alone it has everything before its knots as well; as one of several types only its own.
            let last = values.len().checked_sub(1 + 2 * ways).map_or_else(|| record.wrong(), Ok)?;
            let (Value::List(times), Value::List(knots)) = (&values[last + way], &values[last + ways + way]) else {
                return record.wrong();
            };
            let mut out = Vec::new();
            for (times, knot) in times.iter().zip(knots) {
                let (Some(times), Some(knot)) = (whole(times), knot.number()) else { return record.wrong() };
                if times > all || out.len() + times > all {
                    return record.wrong();
                }
                out.extend(std::iter::repeat_n(knot, times));
            }
            return if times.len() == knots.len() { Ok(out) } else { record.wrong() };
        }
        let is = |start: &str| record.is(&format!("{start}_{of}"));
        let (inner, repeat) = if is("QUASI_UNIFORM") {
            (count - degree, 1)
        } else if is("BEZIER") && degree > 0 && (count - 1).is_multiple_of(degree) {
            ((count - 1) / degree, degree)
        } else if is("UNIFORM") {
            return Ok((0..all).map(|i| i as f64).collect());
        } else {
            return record.wrong();
        };
        let mut out = vec![0.0; degree + 1];
        (1..inner).for_each(|k| out.extend(std::iter::repeat_n(k as f64, repeat)));
        out.extend(std::iter::repeat_n(inner as f64, degree + 1));
        Ok(out)
    }

    // --- faces -------------------------------------------------------------------------------------

    fn surface(&self, id: u64, units: Units, deep: usize) -> Result<Form> {
        let record = self.get(id)?;
        if deep > 8 {
            return record.wrong();
        }
        let place = || self.placement(record.id(1)?, units.length);
        let plain_or = |found: Option<(Surface, bool)>, other: &'static str| {
            found.map_or(Form::Other(other), |(surface, agrees)| Form::Plain(surface, agrees))
        };
        Ok(match record.kind() {
            "PLANE" => {
                let at = place()?;
                Form::Plain(Surface::Plane { o: at.o, n: at.z }, true)
            }
            "CYLINDRICAL_SURFACE" => {
                let at = place()?;
                Form::Plain(Surface::Cylinder { o: at.o, axis: at.z, r: self.length(&record, 2, units)? }, true)
            }
            "CONICAL_SURFACE" => {
                let (at, r) = (place()?, record.number(2)? * units.length);
                let half = record.number(3)? * units.angle;
                if !((0.0..FAR).contains(&r) && (1e-7..FRAC_PI_2 - 1e-7).contains(&half.abs())) {
                    return record.wrong();
                }
                let axis = if half > 0.0 { at.z } else { -at.z };
                let half = half.abs();
                Form::Plain(Surface::Cone { o: at.o - axis * (r / half.tan()), axis, half }, true)
            }
            "SPHERICAL_SURFACE" => {
                Form::Plain(Surface::Sphere { o: place()?.o, r: self.length(&record, 2, units)? }, true)
            }
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => {
                let at = place()?;
                let (major, minor) = (self.length(&record, 2, units)?, self.length(&record, 3, units)?);
                if record.kind().starts_with('D') && !record.yes(4)? {
                    return Ok(Form::Other("the inside of a torus that crosses itself"));
                }
                Form::Plain(Surface::Torus { o: at.o, axis: at.z, major, minor }, true)
            }
            "RECTANGULAR_TRIMMED_SURFACE" | "CURVE_BOUNDED_SURFACE" => self.surface(record.id(1)?, units, deep + 1)?,
            "OFFSET_SURFACE" => match self.surface(record.id(1)?, units, deep + 1)? {
                Form::Plain(surface, agrees) => {
                    let by = record.number(2)? * units.length;
                    let moved = surface.offset(if agrees { by } else { -by });
                    plain_or(moved.map(|s| (s, agrees)), "offset")
                }
                other => other,
            },
            "SURFACE_OF_REVOLUTION" => {
                let axis = self.get(record.id(2)?)?;
                let (o, z) = (self.point(axis.id(1)?, units.length)?, self.direction(axis.id(2)?)?);
                let turns: Vec<Frame> = (0..12).map(|i| Frame::rotation(o, z, f64::from(i) * 0.5)).collect();
                let along = self.swept(record.id(1)?, units)?;
                let samples = along.iter().flat_map(|(p, d)| {
                    let round = z.cross(*p - o);
                    turns.iter().map(move |turn| (turn.point(*p), turn.dir(round), turn.dir(*d)))
                });
                plain_or(plain(&normals(samples.collect())), "turned about an axis")
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let vector = self.get(record.id(2)?)?;
                let way = self.direction(vector.id(1)?)?;
                let along = self.swept(record.id(1)?, units)?;
                let samples = along.iter().flat_map(|(p, d)| [0.0, 1.0].map(|h| (*p + way * h, *d, way)));
                plain_or(plain(&normals(samples.collect())), "swept along a line")
            }
            _ if record.parts.iter().any(|(name, _)| is_spline(name, "SURFACE")) => {
                plain_or(self.net(&record, units)?, "free-form")
            }
            _ => Form::Other("of another kind"),
        })
    }

    /// Points all along a curve that a surface is swept from, with the way it goes on there.
    fn swept(&self, id: u64, units: Units) -> Result<Vec<(V3, V3)>> {
        let record = self.get(id)?;
        if record.kind() == "LINE" {
            let (p, vector) = (self.point(record.id(1)?, units.length)?, self.get(record.id(2)?)?);
            let d = self.direction(vector.id(1)?)?;
            return Ok((0..5).map(|i| (p + d * f64::from(i), d)).collect());
        }
        Ok(match self.curve(id, units, None, 0)? {
            (Path::Ellipse { frame, major, minor }, _) => (0..24)
                .map(|i| (f64::from(i) * 0.25).sin_cos())
                .map(|(s, c)| {
                    let at = |x: f64, y: f64| frame.x * (major * x) + frame.y * (minor * y);
                    (frame.o + at(c, s), at(-s, c))
                })
                .collect(),
            (Path::Spline(spline), way) => {
                let n = 2 * spline.degree + 1;
                let spans = spline.stretches().take(2000);
                let looks = spans.flat_map(|(a, b)| (0..=n).map(move |i| a + (b - a) * i as f64 / n as f64));
                looks.map(|t| spline.on(t)).map(|(p, d)| (p, if way { d } else { -d })).collect()
            }
            (Path::Line, _) => return record.wrong(),
        })
    }

    /// The plain surface that a B-spline surface is.
    fn net(&self, record: &Record, units: Units) -> Result<Option<(Surface, bool)>> {
        let several = record.parts.len() > 1;
        let own = record.part("B_SPLINE_SURFACE").filter(|_| several);
        let (u, v, rows) = match own.or_else(|| record.parts[0].1.get(1..)) {
            Some([u, v, Value::List(rows), ..]) => (whole(u), whole(v), rows),
            _ => return record.wrong(),
        };
        let (Some(u), Some(v)) = (u, v) else { return record.wrong() };
        let weights = match record.part("RATIONAL_B_SPLINE_SURFACE") {
            Some([Value::List(list)]) if several && list.len() == rows.len() => Some(list),
            Some(_) => return record.wrong(),
            None => None,
        };
        let (mut points, mut heavy) = (Vec::new(), Vec::new());
        let across = rows.first().map_or(0, |row| if let Value::List(row) = row { row.len() } else { 0 });
        for (i, row) in rows.iter().enumerate() {
            let Value::List(row) = row else { return record.wrong() };
            let own = match weights.map(|list| &list[i]) {
                Some(Value::List(list)) => Some(list.as_slice()),
                Some(_) => return record.wrong(),
                None => None,
            };
            if row.len() != across {
                return record.wrong();
            }
            let (own, each) = self.points(&refs(row, record)?, own, units, record)?;
            points.extend(own);
            heavy.extend(each);
        }
        let us = self.knots(record, "SURFACE", 0, u, rows.len())?;
        let vs = self.knots(record, "SURFACE", 1, v, across)?;
        plain::spline([u, v], [us, vs], points, heavy).or_else(|_| record.wrong())
    }

    fn body(&mut self, record: &Record, units: Units) -> Result<Outline> {
        let mut shells = vec![record.id(1)?];
        if record.kind() == "BREP_WITH_VOIDS" {
            shells.extend(record.ids(2)?);
        }
        let mut out = Outline::default();
        let (mut points, mut rims) = (HashMap::new(), HashMap::new());
        for (number, shell) in shells.into_iter().enumerate() {
            let mut shell = self.get(shell)?;
            if shell.kind() == "ORIENTED_CLOSED_SHELL" {
                shell = self.get(shell.id(2)?)?;
            }
            if shell.kind() != "CLOSED_SHELL" {
                return shell.wrong();
            }
            for face in shell.ids(1)? {
                if out.patches.len() >= FACES {
                    return Err(KernelError::Unsupported(format!("A STEP file of more than {FACES} faces")));
                }
                self.face(face, number as u32, units, &mut out, &mut points, &mut rims)?;
            }
        }
        Ok(out)
    }

    fn face(
        &mut self,
        id: u64,
        shell: u32,
        units: Units,
        out: &mut Outline,
        points: &mut HashMap<u64, u32>,
        rims: &mut HashMap<u64, u32>,
    ) -> Result<()> {
        let mut record = self.get(id)?;
        let mut turned = false;
        if record.kind() == "ORIENTED_FACE" {
            turned = !record.yes(3)?;
            record = self.get(record.id(2)?)?;
        }
        if !["ADVANCED_FACE", "FACE_SURFACE"].contains(&record.kind()) {
            return record.wrong();
        }
        let (mut surface, mut agrees) = match self.surface(record.id(2)?, units, 0)? {
            Form::Plain(surface, agrees) => (surface, agrees == record.yes(3)?),
            Form::Other(kind) => {
                *self.odd.entry(kind).or_default() += 1;
                // Counted among the faces, but there is nothing to trim.
                let nothing = Surface::Plane { o: V3::ZERO, n: V3::Z };
                out.patches.push(Patch { surface: nothing, flip: false, loops: Vec::new(), shell });
                return Ok(());
            }
        };
        let mut loops = Vec::new();
        for bound in record.ids(1)? {
            let bound = self.get(bound)?;
            if !["FACE_OUTER_BOUND", "FACE_BOUND"].contains(&bound.kind()) {
                return bound.wrong();
            }
            let ring = self.get(bound.id(1)?)?;
            match ring.kind() {
                "EDGE_LOOP" => {
                    let mut walk = Vec::new();
                    for edge in ring.ids(1)? {
                        let edge = self.get(edge)?;
                        if edge.kind() != "ORIENTED_EDGE" {
                            return edge.wrong();
                        }
                        walk.push((self.rim(edge.id(3)?, units, out, points, rims)?, edge.yes(4)?));
                    }
                    // Each bound says whether it is walked as written, and a face turned over turns all.
                    if !bound.yes(2)? {
                        walk = walk.into_iter().rev().map(|(e, way)| (e, !way)).collect();
                    }
                    if !walk.is_empty() {
                        loops.push(walk);
                    }
                }
                // A point that the face closes in, like the tip of a cone: the surface tells that.
                "VERTEX_LOOP" => {}
                kind => return Err(KernelError::Unsupported(format!("A face inside a {}", words(kind)))),
            }
        }
        // The other half of the double cone goes by the same numbers.
        if let Surface::Cone { o, axis, half } = surface
            && let Some((e, _)) = loops.iter().flatten().next()
        {
            let ends = out.rims[*e as usize].ends.map(|p| (out.points[p as usize] - o).dot(axis));
            if ends[0].min(ends[1]) < -1e-6 && ends[0].max(ends[1]) < 1e-6 {
                surface = Surface::Cone { o, axis: -axis, half };
                agrees = !agrees;
            }
        }
        if turned {
            agrees = !agrees;
            for walk in &mut loops {
                *walk = walk.iter().rev().map(|(e, way)| (*e, !way)).collect();
            }
        }
        out.patches.push(Patch { surface, flip: !agrees, loops, shell });
        Ok(())
    }

    fn rim(
        &self,
        id: u64,
        units: Units,
        out: &mut Outline,
        points: &mut HashMap<u64, u32>,
        rims: &mut HashMap<u64, u32>,
    ) -> Result<u32> {
        if let Some(rim) = rims.get(&id) {
            return Ok(*rim);
        }
        let record = self.get(id)?;
        if record.kind() != "EDGE_CURVE" {
            return record.wrong();
        }
        let mut end = |i: usize| -> Result<u32> {
            let vertex = record.id(i)?;
            if let Some(point) = points.get(&vertex) {
                return Ok(*point);
            }
            let there = self.get(vertex)?;
            if there.kind() != "VERTEX_POINT" {
                return there.wrong();
            }
            out.points.push(self.point(there.id(1)?, units.length)?);
            points.insert(vertex, out.points.len() as u32 - 1);
            Ok(out.points.len() as u32 - 1)
        };
        let ends = [end(1)?, end(2)?];
        let between = ends.map(|p| out.points[p as usize]);
        let (path, way) = self.curve(record.id(3)?, units, Some(between), 0)?;
        let mut along = way == record.yes(4)?;
        // One that is drawn from one of the points to the other says which way by itself.
        if let Path::Spline(spline) = &path {
            let [from, to] = <[f64; 2]>::from(spline.range()).map(|t| spline.at(t));
            let is = |a: V3, b: V3| from.dist(a) < 1e-6 && to.dist(b) < 1e-6 && a.dist(b) > 1e-5;
            along = is(between[0], between[1]) || (along && !is(between[1], between[0]));
        }
        out.rims.push(Rim { path, ends, along });
        rims.insert(id, out.rims.len() as u32 - 1);
        Ok(out.rims.len() as u32 - 1)
    }
}

/// What an item is that is no solid told by its faces. None for one that is no shape, such as a placement.
fn other(item: &Record) -> Option<String> {
    if let Some((_, what)) = OTHER.iter().chain(&ALONE).find(|(kind, _)| item.is(kind)) {
        return Some((*what).into());
    }
    if HARMLESS.iter().any(|kind| item.is(kind)) || item.parts.iter().any(|(name, _)| is_spline(name, "CURVE")) {
        return None;
    }
    let own = item.parts.iter().map(|(name, _)| &**name).find(|name| !GENERAL.contains(name));
    Some(short(&words(own.unwrap_or(item.kind()))))
}

/// A name without what programs write when there is none.
fn tidy(name: &str) -> String {
    let name = short(name);
    if ["NONE", "UNNAMED", "SOLID", "$"].iter().any(|n| n.eq_ignore_ascii_case(&name)) { String::new() } else { name }
}

/// What a file calls something, which each body in it can get a copy of.
fn short(text: &str) -> String {
    text.trim().chars().take(NAME).collect()
}

/// `HYPERBOLA` as a word for a person.
fn words(kind: &str) -> String {
    kind.to_ascii_lowercase().replace('_', " ")
}

fn is_spline(name: &str, of: &str) -> bool {
    ["B_SPLINE", "BEZIER", "UNIFORM", "QUASI_UNIFORM"].iter().any(|start| name == format!("{start}_{of}"))
        || name == format!("B_SPLINE_{of}_WITH_KNOTS")
}

fn spline(
    record: &Record,
    degree: usize,
    knots: Vec<f64>,
    (points, weights): (Vec<V3>, Vec<f64>),
) -> Result<(Path, bool)> {
    let curve = NurbsCurve::new(degree, knots, points, weights).or_else(|_| record.wrong())?;
    Ok((Path::Spline(curve), true))
}

fn whole(value: &Value) -> Option<usize> {
    value.number().filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n < 1e9).map(|n| n as usize)
}

fn refs(list: &[Value], record: &Record) -> Result<Vec<u64>> {
    list.iter().map(|v| if let Value::Ref(id) = v { Ok(*id) } else { record.wrong() }).collect()
}
