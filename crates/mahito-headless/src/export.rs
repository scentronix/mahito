//! Files for other programs: STEP with the exact shape, STL and 3MF as meshes.

use std::fmt::Write;
use std::sync::Arc;

use mahito_kernel::{Bounds, Brep, EdgeCurve, Frame, Nurbs, NurbsCurve, Result, Surface, V3};

use crate::pack::zip;

/// A body by name, in the coordinates it is to be written in.
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    pub brep: Arc<Brep>,
}

/// A component with what is placed in it.
#[derive(Clone, Debug)]
pub struct Product {
    pub name: String,
    pub bodies: Vec<Part>,
    /// The name of each placement, where it is, and which product it places.
    pub children: Vec<(String, Frame, usize)>,
}

/// The facets a full turn is cut into for `MeshRefinementSettings`: high, medium and low.
pub(crate) fn fineness(refinement: usize) -> usize {
    [180, 72, 36].get(refinement).copied().unwrap_or(72)
}

/// Model units are centimetres; every file is in millimetres.
pub(crate) const MM: f64 = 10.0;

// --- meshes ------------------------------------------------------------------------------------

pub fn stl(parts: &[Part], binary: bool) -> Vec<u8> {
    let mut triangles = Vec::new();
    for part in parts {
        let solid = &part.brep.solid;
        for (t, facet) in solid.triangles() {
            let [a, b, c] = t.map(|p| solid.points[p as usize] * MM);
            let [p, q, r] = [a, b, c].map(|v| v.array().map(|x| x as f32));
            // One with two corners in the same place joins nothing. One with its corners in line does.
            if p == q || q == r || r == p {
                continue;
            }
            let n = (b - a).cross(c - a);
            let n = if n.len() > 1e-12 { n.unit() } else { solid.facets[facet as usize].flat.n };
            triangles.push([n, a, b, c]);
        }
    }
    if binary {
        let mut out = vec![0u8; 80];
        out[..6].copy_from_slice(b"Mahito");
        out.extend((triangles.len() as u32).to_le_bytes());
        for t in &triangles {
            out.extend(t.iter().flat_map(|v| v.array()).flat_map(|x| (x as f32).to_le_bytes()));
            out.extend([0, 0]);
        }
        return out;
    }
    let mut out = String::from("solid Mahito\n");
    let point = |v: &V3| format!("{} {} {}", v.x as f32, v.y as f32, v.z as f32);
    for [n, corners @ ..] in &triangles {
        let _ = writeln!(out, "facet normal {}\nouter loop", point(n));
        for c in corners {
            let _ = writeln!(out, "vertex {}", point(c));
        }
        out.push_str("endloop\nendfacet\n");
    }
    out.push_str("endsolid Mahito\n");
    out.into_bytes()
}

fn escaped(text: &str) -> String {
    // XML has no way to write most control characters.
    text.replace(char::is_control, " ")
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The bodies in a 3MF file, each as an object of its own. What is not closed may not be a `model` there.
pub(crate) fn three_mf_model(name: &str, parts: &[Part]) -> String {
    let mut model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" \
         xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n\
         <metadata name=\"Title\">{}</metadata>\n<metadata name=\"Application\">Mahito</metadata>\n<resources>\n",
        escaped(name)
    );
    for (i, part) in parts.iter().enumerate() {
        let solid = &part.brep.solid;
        let _ = writeln!(
            model,
            "<object id=\"{}\" type=\"{}\" name=\"{}\"><mesh><vertices>",
            i + 1,
            if solid.open.is_some() { "surface" } else { "model" },
            escaped(&part.name)
        );
        for p in &solid.points {
            let _ = writeln!(model, "<vertex x=\"{:.6}\" y=\"{:.6}\" z=\"{:.6}\"/>", p.x * MM, p.y * MM, p.z * MM);
        }
        model.push_str("</vertices><triangles>\n");
        for ([a, b, c], _) in solid.triangles() {
            let _ = writeln!(model, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
        }
        model.push_str("</triangles></mesh></object>\n");
    }
    model.push_str("</resources>\n<build>\n");
    for i in 1..=parts.len() {
        let _ = writeln!(model, "<item objectid=\"{i}\"/>");
    }
    model.push_str("</build>\n</model>\n");
    model
}

/// 3MF: a ZIP archive.
pub fn three_mf(name: &str, parts: &[Part]) -> Vec<u8> {
    let model = three_mf_model(name, parts);
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
        <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
    let links = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" \
        Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    zip(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", links.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ])
}

// --- STEP --------------------------------------------------------------------------------------

/// Text in a STEP file: quotes are doubled, and anything past ASCII is written as its code.
fn quoted(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                let codes: String = c.encode_utf16(&mut units).iter().map(|u| format!("{u:04X}")).collect();
                let _ = write!(out, "\\X2\\{codes}\\X0\\");
            }
        }
    }
    out.push('\'');
    out
}

/// A real number, which in STEP always has a point.
fn real(x: f64) -> String {
    let x = if x.abs() < 1e-12 { 0.0 } else { x };
    let text = format!("{x}");
    if text.contains('.') { text } else { text + "." }
}

fn reals(list: &[f64]) -> String {
    let list: Vec<String> = list.iter().copied().map(real).collect();
    format!("({})", list.join(","))
}

fn logical(is: bool) -> &'static str {
    if is { ".T." } else { ".F." }
}

/// How often each knot is there, and the knots once each.
fn multiplicities(knots: &[f64]) -> (String, String) {
    let mut each: Vec<(f64, usize)> = Vec::new();
    for &knot in knots {
        match each.last_mut() {
            Some((last, n)) if *last == knot => *n += 1,
            _ => each.push((knot, 1)),
        }
    }
    let times: Vec<String> = each.iter().map(|(_, n)| n.to_string()).collect();
    (format!("({})", times.join(",")), reals(&each.iter().map(|(knot, _)| *knot).collect::<Vec<_>>()))
}

fn refs(list: &[usize]) -> String {
    let list: Vec<String> = list.iter().map(|n| format!("#{n}")).collect();
    format!("({})", list.join(","))
}

#[derive(Default)]
struct Step {
    out: String,
    count: usize,
}

impl Step {
    fn add(&mut self, entity: impl AsRef<str>) -> usize {
        self.count += 1;
        let _ = writeln!(self.out, "#{}={};", self.count, entity.as_ref());
        self.count
    }

    fn point(&mut self, p: V3) -> usize {
        let p = p * MM;
        self.add(format!("CARTESIAN_POINT('',({},{},{}))", real(p.x), real(p.y), real(p.z)))
    }

    fn direction(&mut self, d: V3) -> usize {
        self.add(format!("DIRECTION('',({},{},{}))", real(d.x), real(d.y), real(d.z)))
    }

    fn placement(&mut self, f: &Frame) -> usize {
        let (o, z, x) = (self.point(f.o), self.direction(f.z), self.direction(f.x));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"))
    }

    fn curve(&mut self, brep: &Brep, e: usize) -> Result<usize> {
        let edge = &brep.edges[e];
        Ok(match &edge.curve {
            EdgeCurve::Line => {
                let (a, b) = (edge.points[0], edge.points[edge.points.len() - 1]);
                let (p, d) = (self.point(a), self.direction((b - a).unit()));
                let v = self.add(format!("VECTOR('',#{d},1.)"));
                self.add(format!("LINE('',#{p},#{v})"))
            }
            EdgeCurve::Circle { frame, r, .. } => {
                let at = self.placement(frame);
                self.add(format!("CIRCLE('',#{at},{})", real(r * MM)))
            }
            EdgeCurve::Ellipse { frame, major, minor, .. } => {
                let at = self.placement(frame);
                self.add(format!("ELLIPSE('',#{at},{},{})", real(major * MM), real(minor * MM)))
            }
            EdgeCurve::Free => self.spline(&brep.spline(e)?, edge.closed()),
        })
    }

    fn spline(&mut self, curve: &NurbsCurve, closed: bool) -> usize {
        let control: Vec<usize> = curve.points.iter().map(|p| self.point(*p)).collect();
        let (times, knots) = multiplicities(&curve.knots);
        let shape = format!("{},{},.UNSPECIFIED.,{},.F.", curve.degree, refs(&control), logical(closed));
        self.add(if curve.is_rational() {
            format!(
                "(BOUNDED_CURVE()B_SPLINE_CURVE({shape})B_SPLINE_CURVE_WITH_KNOTS({times},{knots},.UNSPECIFIED.)CURVE()\
                 GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE({})REPRESENTATION_ITEM(''))",
                reals(&curve.weights)
            )
        } else {
            format!("B_SPLINE_CURVE_WITH_KNOTS('',{shape},{times},{knots},.UNSPECIFIED.)")
        })
    }

    fn free_form(&mut self, s: &Nurbs) -> usize {
        let along_v = s.count()[1];
        let control: Vec<usize> = s.points().iter().map(|p| self.point(*p)).collect();
        let rows: Vec<String> = control.chunks(along_v).map(refs).collect();
        let [du, dv] = s.degree();
        let [closed_u, closed_v] = s.closed().map(logical);
        let shape = format!("{du},{dv},({}),.UNSPECIFIED.,{closed_u},{closed_v},.F.", rows.join(","));
        let [(times_u, knots_u), (times_v, knots_v)] = s.knots().map(multiplicities);
        let knots = format!("{times_u},{times_v},{knots_u},{knots_v},.UNSPECIFIED.");
        self.add(if s.is_rational() {
            let weights: Vec<String> = s.weights().chunks(along_v).map(reals).collect();
            format!(
                "(BOUNDED_SURFACE()B_SPLINE_SURFACE({shape})B_SPLINE_SURFACE_WITH_KNOTS({knots})\
                 GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE())",
                weights.join(",")
            )
        } else {
            format!("B_SPLINE_SURFACE_WITH_KNOTS('',{shape},{knots})")
        })
    }

    /// The surface of a face, and whether its STEP normal points out of the body.
    fn surface(&mut self, brep: &Brep, f: usize) -> (usize, bool) {
        let face = &brep.faces[f];
        let out = brep.normal(f, face.inside);
        let surface = brep.surface(f);
        let agrees = surface.normal(face.inside).dot(out) > 0.0;
        match *surface {
            Surface::Free(ref s) => (self.free_form(s), agrees),
            Surface::Plane { .. } => {
                let at = self.placement(&Frame::from_normal(face.inside, out));
                (self.add(format!("PLANE('',#{at})")), true)
            }
            Surface::Cylinder { o, axis, r } => {
                let at = self.placement(&Frame::from_normal(o, axis));
                (self.add(format!("CYLINDRICAL_SURFACE('',#{at},{})", real(r * MM))), agrees)
            }
            Surface::Cone { o, axis, half } => {
                // Placed where the face is: a cone at its apex has no radius to give.
                let h = (face.inside - o).dot(axis);
                let at = self.placement(&Frame::from_normal(o + axis * h, axis));
                let r = real(h * half.tan() * MM);
                (self.add(format!("CONICAL_SURFACE('',#{at},{r},{})", real(half))), agrees)
            }
            Surface::Sphere { o, r } => {
                let at = self.placement(&Frame { o, ..Frame::WORLD });
                (self.add(format!("SPHERICAL_SURFACE('',#{at},{})", real(r * MM))), agrees)
            }
            Surface::Torus { o, axis, major, minor } => {
                let at = self.placement(&Frame::from_normal(o, axis));
                (self.add(format!("TOROIDAL_SURFACE('',#{at},{},{})", real(major * MM), real(minor * MM))), agrees)
            }
        }
    }

    /// A solid, or each of the connected pieces of a body of surfaces.
    fn body(&mut self, part: &Part) -> Result<Vec<usize>> {
        let brep = &*part.brep;
        let vertices: Vec<usize> = brep
            .vertices
            .iter()
            .map(|v| {
                let p = self.point(*v);
                self.add(format!("VERTEX_POINT('',#{p})"))
            })
            .collect();
        let edges: Vec<usize> = brep
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let curve = self.curve(brep, i)?;
                let [a, b] = e.vertices.map(|v| vertices[v as usize]);
                Ok(self.add(format!("EDGE_CURVE('',#{a},#{b},#{curve},.T.)")))
            })
            .collect::<Result<_>>()?;
        let faces: Vec<usize> = (0..brep.faces.len()).map(|f| self.face(brep, f, &edges)).collect();
        // Faces that hang together by their edges make a shell: the outside, or a hollow in it.
        let mut shells = mahito_kernel::solid::Sets::new(faces.len());
        for e in &brep.edges {
            shells.join(e.faces[0], e.faces[1]);
        }
        let mut found: Vec<(u32, Vec<usize>, Bounds)> = Vec::new();
        for (f, face) in brep.faces.iter().enumerate() {
            let root = shells.find(f as u32);
            let points = face.facets.iter().flat_map(|i| brep.solid.facets[*i as usize].loops.iter().flatten());
            let bounds = Bounds::of(points.map(|p| brep.solid.points[*p as usize]));
            match found.iter_mut().find(|s| s.0 == root) {
                Some((_, list, b)) => {
                    list.push(faces[f]);
                    *b = b.join(&bounds);
                }
                None => found.push((root, vec![faces[f]], bounds)),
            }
        }
        found.sort_by(|a, b| b.2.size().total_cmp(&a.2.size()));
        let name = quoted(&part.name);
        if brep.solid.open.is_some() {
            let pieces = found.iter().map(|(_, list, _)| {
                let shell = self.add(format!("OPEN_SHELL('',{})", refs(list)));
                self.add(format!("SHELL_BASED_SURFACE_MODEL({name},(#{shell}))"))
            });
            return Ok(pieces.collect());
        }
        let mut closed: Vec<usize> =
            found.iter().map(|(_, list, _)| self.add(format!("CLOSED_SHELL('',{})", refs(list)))).collect();
        let outer = closed.remove(0);
        if closed.is_empty() {
            return Ok(vec![self.add(format!("MANIFOLD_SOLID_BREP({name},#{outer})"))]);
        }
        let hollows: Vec<usize> =
            closed.into_iter().map(|s| self.add(format!("ORIENTED_CLOSED_SHELL('',*,#{s},.T.)"))).collect();
        Ok(vec![self.add(format!("BREP_WITH_VOIDS({name},#{outer},{})", refs(&hollows)))])
    }

    fn face(&mut self, brep: &Brep, f: usize, edges: &[usize]) -> usize {
        let face = &brep.faces[f];
        let (surface, same) = self.surface(brep, f);
        let mut bounds = Vec::new();
        for (i, ring) in face.loops.iter().enumerate() {
            let ring: Vec<usize> = ring
                .iter()
                .map(|(e, forward)| {
                    let way = if *forward { ".T." } else { ".F." };
                    self.add(format!("ORIENTED_EDGE('',*,*,#{},{way})", edges[*e as usize]))
                })
                .collect();
            let ring = self.add(format!("EDGE_LOOP('',{})", refs(&ring)));
            // Which loop is the outer one means something on a plane only.
            let word = if i == 0 && brep.surface(f).is_plane() { "FACE_OUTER_BOUND" } else { "FACE_BOUND" };
            bounds.push(self.add(format!("{word}('',#{ring},.T.)")));
        }
        // A closed face has no edge, and a cone's tip is a point: each is bounded by a vertex.
        let tip = match *brep.surface(f) {
            Surface::Cone { o, .. } => {
                let mut points = face.facets.iter().flat_map(|i| brep.solid.facets[*i as usize].loops.iter().flatten());
                points.any(|p| brep.solid.points[*p as usize].dist(o) < 1e-7).then_some(o)
            }
            Surface::Sphere { o, r } if bounds.is_empty() => Some(o + V3::Z * r),
            _ if bounds.is_empty() => Some(brep.surface(f).project(face.inside)),
            _ => None,
        };
        if let Some(tip) = tip {
            let p = self.point(tip);
            let v = self.add(format!("VERTEX_POINT('',#{p})"));
            let ring = self.add(format!("VERTEX_LOOP('',#{v})"));
            bounds.push(self.add(format!("FACE_BOUND('',#{ring},.T.)")));
        }
        let same = if same { ".T." } else { ".F." };
        self.add(format!("ADVANCED_FACE('',{},#{surface},{same})", refs(&bounds)))
    }
}

/// The exact shape as an AP214 file: products with their bodies, placed in one another. The
/// first product is the whole.
pub fn step(products: &[Product]) -> Result<String> {
    let mut s = Step::default();
    let app = s.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    s.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let product_context = s.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let part_context = s.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let mm = s.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let rad = s.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let sr = s.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let near =
        s.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#{mm},'distance_accuracy_value','')"));
    let context = s.add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{near}))\
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('',''))"
    ));
    let mut made = Vec::new();
    for product in products {
        let name = quoted(&product.name);
        let p = s.add(format!("PRODUCT({name},{name},'',(#{product_context}))"));
        s.add(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{p}))"));
        let version = s.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{p})"));
        let definition = s.add(format!("PRODUCT_DEFINITION('design','',#{version},#{part_context})"));
        let origin = s.placement(&Frame::WORLD);
        let places: Vec<usize> = product.children.iter().map(|(_, at, _)| s.placement(at)).collect();
        let (sheets, solids): (Vec<&Part>, _) = product.bodies.iter().partition(|b| b.brep.solid.open.is_some());
        let mut write = |list: &[&Part]| Ok(list.iter().map(|b| s.body(b)).collect::<Result<Vec<_>>>()?.concat());
        let (solids, sheets): (Vec<usize>, Vec<usize>) = (write(&solids)?, write(&sheets)?);
        // What holds solids cannot hold surfaces, so next to those they get a representation of their own.
        let apart = !sheets.is_empty() && !solids.is_empty();
        let (within, beside) = if sheets.is_empty() { (&solids, &[][..]) } else { (&sheets, &solids[..]) };
        let advanced = "ADVANCED_BREP_SHAPE_REPRESENTATION";
        let kind = if sheets.is_empty() && !solids.is_empty() { advanced } else { "SHAPE_REPRESENTATION" };
        let items: Vec<usize> =
            std::iter::once(origin).chain(places.iter().copied()).chain(within.iter().copied()).collect();
        let shape = s.add(format!("{kind}({name},{},#{context})", refs(&items)));
        if apart {
            let items: Vec<usize> = std::iter::once(origin).chain(beside.iter().copied()).collect();
            let other = s.add(format!("{advanced}({name},{},#{context})", refs(&items)));
            s.add(format!("SHAPE_REPRESENTATION_RELATIONSHIP('','',#{shape},#{other})"));
        }
        let holder = s.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        s.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{holder},#{shape})"));
        made.push((definition, shape, origin, places));
    }
    for (product, (parent, parent_shape, _, places)) in products.iter().zip(&made) {
        for ((name, _, child), place) in product.children.iter().zip(places) {
            let (definition, shape, origin, _) = &made[*child];
            let name = quoted(name);
            let used = s.add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE({name},{name},'',#{parent},#{definition},$)"));
            let holder = s.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{used})"));
            let moved = s.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{origin},#{place})"));
            let link = s.add(format!(
                "(REPRESENTATION_RELATIONSHIP('','',#{shape},#{parent_shape})\
                 REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{moved})SHAPE_REPRESENTATION_RELATIONSHIP())"
            ));
            s.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{link},#{holder})"));
        }
    }
    let name = quoted(products.first().map_or("", |p| &p.name));
    Ok(format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Mahito model'),'2;1');\n\
         FILE_NAME({name},'{}',(''),(''),'Mahito {}','Mahito','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 3 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        mahito_script::now(),
        env!("CARGO_PKG_VERSION"),
        s.out
    ))
}

/// The box round several parts.
pub(crate) fn bounds(parts: &[Part]) -> Bounds {
    parts.iter().fold(Bounds::EMPTY, |b, p| b.join(&p.brep.bounds))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mahito_kernel::{Curve, Ends, Loop, Profile, Registry, Ways, prism, v2};

    use super::*;

    #[test]
    fn step_text_is_plain_ascii() {
        assert_eq!(quoted("it's"), "'it''s'");
        assert_eq!(quoted("ø5"), "'\\X2\\00F8\\X0\\5'");
        assert_eq!(real(3.0), "3.");
        assert_eq!(real(-1e-15), "0.");
        assert_eq!(real(0.25), "0.25");
    }

    #[test]
    fn an_stl_closes_where_corners_are_in_line() {
        // Six holes in a row in a plate at a slant, so that their corners are in line but for rounding.
        let (sin, cos) = 5f64.to_radians().sin_cos();
        let polygon = |points: [(f64, f64); 4]| -> Loop {
            let p = points.map(|(x, y)| v2(x * cos - y * sin, x * sin + y * cos));
            (0..4).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % 4] }, "side".into())).collect()
        };
        let hole = |y: f64| polygon([(0.6, y), (0.5, y + 0.1), (0.4, y), (0.5, y - 0.1)]);
        let mut loops = vec![polygon([(0.0, 0.0), (1.0, 0.0), (1.0, 6.0), (0.0, 6.0)])];
        loops.extend((0..6).map(|i| hole(f64::from(i) + 0.5)));
        let ends = Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO };
        let plate = prism(&mut Registry::default(), &Frame::WORLD, &Profile::new(loops), 0.0, 1.0, 0.0, &ends)
            .expect("a plate");
        let file = stl(&[Part { name: "plate".into(), brep: Arc::new(Brep::of(&plate)) }], true);
        let mut edges: HashMap<[&[u8]; 2], i32> = HashMap::new();
        for triangle in file[84..].chunks(50) {
            let corner = |i: usize| &triangle[12 * (i + 1)..12 * (i + 2)];
            for (a, b) in [(0, 1), (1, 2), (2, 0)].map(|(i, j)| (corner(i), corner(j))) {
                *edges.entry([a, b]).or_default() += 1;
                *edges.entry([b, a]).or_default() -= 1;
            }
        }
        assert_eq!(edges.values().filter(|n| **n != 0).count(), 0);
    }

    #[test]
    fn names_leave_a_3mf_well_formed() {
        assert_eq!(escaped("a<b> & \"c\"\u{1}\u{b}d"), "a&lt;b&gt; &amp; &quot;c&quot;  d");
    }
}
