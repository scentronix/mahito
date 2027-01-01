//! Draws an SVG file into a sketch as Fusion's `Sketch.importSVG` does, which is not always what the file
//! shows. What that is by a known rule but looks otherwise than the file is refused, and so is what Fusion
//! has no rule for.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_4, PI, TAU};

use mahito_kernel::{V2, v2};
use mahito_model::sketch::{Entity, Point, Shape, Sketch};
use mahito_script::Failure;

use crate::Got;
use crate::css::{Sheet, Style};
use crate::xml::{self, Element};

/// What one unit of a file is in cm, whatever its width and its viewBox say.
const PX: f64 = 2.54 / 96.0;
/// Ends nearer than this, in cm, are one point, and lines shorter than this are left out.
const NEAR: f64 = 1e-4;
/// How far, in cm, a curve can be from what the file shows.
const SEEN: f64 = 1e-4;
/// Radii that differ by less, in px, are those of a circle.
const ROUND: f64 = 1e-4;
/// Where Fusion no longer puts a curve exactly, in cm.
const FAR: f64 = 1e5;

/// The bytes of attributes that are read in all. Each `use` of an element reads them again.
const READ: usize = 4 << 20;
/// The rules of its styles.
const RULES: usize = 20_000;
const CURVES: usize = 5_000;
const VISITS: usize = 200_000;
const DEEP: usize = 300;

const SHAPES: [&str; 7] = ["path", "rect", "circle", "ellipse", "line", "polyline", "polygon"];
/// What shows something, and what Fusion leaves out of that.
const OTHERS: [&str; 6] = ["svg", "g", "switch", "use", "text", "tspan"];
const LEFT_OUT: [&str; 3] = ["image", "foreignObject", "a"];

/// Why the drawing ends early.
enum Halt {
    /// Fusion reads no further, and keeps what it has.
    Stop,
    Refused(Failure),
}

type Drawn<T = ()> = Result<T, Halt>;

/// Draws the file with its origin at `at`, and tells what somebody who looks at the file would miss.
pub fn import(sketch: &mut Sketch, bytes: &[u8], at: V2, scale: f64) -> Got<Vec<String>> {
    let file = xml::read(bytes).map_err(|why| Failure::new("FILE_ERROR", format!("The SVG file is broken. {why}")))?;
    if file[0].name != "svg" {
        return Err(Failure::new("FILE_ERROR", "The file is no SVG: its first element is not <svg>."));
    }
    let sheet = Sheet::read(&file, RULES).ok_or_else(too_much)?;
    let mut pen = Pen {
        file: &file,
        sheet: &sheet,
        sketch,
        at,
        scale,
        ends: HashMap::new(),
        targets: targets(&file),
        within: Vec::new(),
        curves: 0,
        visits: 0,
        read: 0,
        last: 0,
        here: v2(0.0, 0.0),
        left_out: BTreeMap::new(),
        hidden: 0,
        cut: false,
        unread: sheet.unread.clone(),
    };
    let stopped = match pen.element(0, Matrix::ONE, Look::PLAIN, 0, 0) {
        Ok(()) => false,
        Err(Halt::Stop) => true,
        Err(Halt::Refused(failure)) => return Err(failure),
    };
    let mut notes = Vec::new();
    if stopped {
        notes.push(format!(
            "Reading stopped at the {}, at a value that is no plain number, as it does in Fusion. That and what comes after it is missing.",
            pen.place(pen.last)
        ));
    }
    if !pen.left_out.is_empty() {
        let all: Vec<_> = pen.left_out.iter().map(|(what, (n, line))| format!("{n} {what} (line {line})")).collect();
        notes.push(format!("Left out, as in Fusion: {}.", all.join(", ")));
    }
    if pen.hidden > 0 {
        notes.push(format!(
            "The file hides some of what it has, and Fusion draws it all the same: {} of its shapes.",
            pen.hidden
        ));
    }
    if pen.cut {
        notes.push("Fusion does not cut anything by a clip-path or a mask, so neither is it here.".into());
    }
    if let Some(first) = pen.unread.first() {
        let more = match pen.unread.len() - 1 {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        notes.push(format!(
            "The file has a style that Mahito does not follow, and Fusion reads none. It can move, reshape or hide something, so compare the sketch with the file: {}{more}.",
            pen.place(*first)
        ));
    }
    if pen.curves == 0 {
        notes.push("Nothing in the file became a curve.".into());
    } else if let Some(note) = size(&file[0], &sheet.of(&file, 0, READ).0, scale) {
        notes.push(note);
    }
    Ok(notes)
}

/// Says so if the file means to be of another size than Fusion makes it.
fn size(svg: &Element, style: &Style, given: f64) -> Option<String> {
    let of = |name: &str| {
        let (value, unit) = number(style.get(name).or(svg.get(name))?.trim())?;
        let px = match unit {
            "" | "px" => 1.0,
            "pt" => 4.0 / 3.0,
            "pc" => 16.0,
            "in" => 96.0,
            "cm" => 1.0 / PX,
            "mm" => 0.1 / PX,
            _ => return None,
        };
        (value > 0.0).then_some(value * px)
    };
    let view = numbers(svg.get("viewBox")?).ok()?;
    let [_, _, w, h] = view[..] else { return None };
    // By how much each side is scaled, and how long it is in mm without that.
    let side =
        |name, units: f64, word| of(name).filter(|_| units > 0.0).map(|is| (is / units, PX * 10.0 * units, word));
    let sides: Vec<_> = side("width", w, "wide").into_iter().chain(side("height", h, "high")).collect();
    let small = *sides.iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    let large = *sides.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    let short = |scale: f64| (scale * 1e6).round() / 1e6;
    let fit: Vec<_> = svg.get("preserveAspectRatio").unwrap_or_default().split_whitespace().collect();
    if let ([a, b], true) = (&sides[..], fit.contains(&"none") && large.0 / small.0 - 1.0 > 1e-3) {
        return Some(format!(
            "The file stretches what it has to {:.2} mm wide and {:.2} mm high, which no scale does. Scale {} makes it as wide, and scale {} as high.",
            a.0 * a.1,
            b.0 * b.1,
            short(a.0),
            short(b.0)
        ));
    }
    let (scale, mm, side) = if fit.contains(&"slice") { large } else { small };
    (given == 1.0 && (scale - 1.0).abs() > 1e-3).then(|| {
        format!(
            "The file says that it is {:.2} mm {side}, which Fusion does not read. At scale 1 it is {mm:.2} mm {side}, and at scale {} what the file says.",
            mm * scale,
            short(scale)
        )
    })
}

/// What `use` finds by an id: beside it, or straight in the defs that are beside it.
struct Targets<'a> {
    beside: HashMap<(usize, &'a str), usize>,
    in_defs: HashMap<(usize, &'a str), usize>,
}

fn targets(file: &[Element]) -> Targets<'_> {
    let (mut beside, mut in_defs) = (HashMap::new(), HashMap::new());
    let named = |i: &usize| (file[*i].name != "use").then_some((file[*i].get("id")?, *i));
    for (parent, element) in file.iter().enumerate() {
        for (id, i) in element.children.iter().filter_map(named) {
            beside.entry((parent, id)).or_insert(i);
        }
        let defs = element.children.iter().filter(|i| file[**i].name == "defs");
        for (id, i) in defs.flat_map(|i| &file[*i].children).filter_map(named) {
            in_defs.entry((parent, id)).or_insert(i);
        }
    }
    Targets { beside, in_defs }
}

/// A point by its number in the sketch and its id, and where it is.
type End = (usize, String, V2);

/// What an element has from those it is in, for whether the file shows it.
#[derive(Clone, Copy)]
struct Look {
    gone: bool,
    hidden: bool,
    fill: bool,
    stroke: bool,
    /// Its stroke is 0 wide.
    thin: bool,
}

impl Look {
    const PLAIN: Look = Look { gone: false, hidden: false, fill: true, stroke: false, thin: false };
}

struct Pen<'a> {
    file: &'a [Element],
    sheet: &'a Sheet,
    sketch: &'a mut Sketch,
    at: V2,
    scale: f64,
    /// The points that ends can share, in cells of `NEAR`.
    ends: HashMap<(i64, i64), Vec<End>>,
    targets: Targets<'a>,
    /// The targets of the `use`s that this one is drawn for.
    within: Vec<usize>,
    curves: usize,
    visits: usize,
    read: usize,
    /// The element that is being drawn.
    last: usize,
    /// Where the pen is, in the units of the element.
    here: V2,
    left_out: BTreeMap<&'static str, (usize, usize)>,
    hidden: usize,
    cut: bool,
    /// The elements with styles that are not followed.
    unread: BTreeSet<usize>,
}

impl Pen<'_> {
    fn place(&self, i: usize) -> String {
        let name = &self.file[i].name;
        let known = SHAPES.iter().chain(&OTHERS).chain(&["style"]).find(|n| *n == name).unwrap_or(&"element");
        format!("<{known}> on line {}", self.file[i].line)
    }

    /// What Fusion draws by a rule, but otherwise than the file shows it.
    fn otherwise<T>(&self, why: &str, hint: &str) -> Drawn<T> {
        let message =
            format!("The {}: {why}. Fusion would draw something else than the file shows.", self.place(self.last));
        Err(Halt::Refused(Failure::new("MODEL_ERROR", message).hint(hint)))
    }

    /// What Fusion has no rule for, or Mahito does not make.
    fn unknown<T>(&self, why: &str, hint: &str) -> Drawn<T> {
        let message = format!("The {}: Mahito does not draw {why}.", self.place(self.last));
        Err(Halt::Refused(Failure::new("NEEDS_FUSION", message).hint(hint)))
    }

    fn skip(&mut self, what: &'static str, line: usize) {
        self.left_out.entry(what).or_insert((0, line)).0 += 1;
    }

    /// `up` is the element that holds it, or the `use` it is drawn for.
    fn element(&mut self, i: usize, m: Matrix, mut look: Look, up: usize, deep: usize) -> Drawn {
        let file = self.file;
        let e = &file[i];
        self.visits += 1;
        if self.visits > VISITS || deep > DEEP {
            return Err(Halt::Refused(too_much()));
        }
        let name = e.name.as_str();
        let bare = e.bare();
        if let Some(what) = LEFT_OUT.iter().find(|n| **n == bare) {
            self.skip(
                match *what {
                    "a" => "<a> with all in it",
                    "image" => "<image>",
                    _ => "<foreignObject>",
                },
                e.line,
            );
            return Ok(());
        }
        let drawable = |name: &str| SHAPES.contains(&name) || OTHERS.contains(&name);
        if !drawable(name) {
            if drawable(bare) {
                self.skip("elements with a prefix to their names", e.line);
            }
            return Ok(());
        }
        self.last = i;
        let (style, read) = self.sheet.of(file, i, READ);
        self.read += read + e.attributes.iter().map(|(name, value)| name.len() + value.len()).sum::<usize>();
        if self.read > READ {
            return Err(Halt::Refused(too_much()));
        }
        if name == "text" || name == "tspan" {
            return self.unknown("text", "Turn it into paths in the program that drew it.");
        }
        let styled = |key: &str| {
            style.get(key).or_else(|| e.get(key).map(str::trim)).filter(|v| !v.eq_ignore_ascii_case("inherit"))
        };
        let is = |key: &str, values: &[&str]| styled(key).map(|v| values.iter().any(|one| v.eq_ignore_ascii_case(one)));
        let zero = |v: &str| v.split_whitespace().all(|v| number(v).is_some_and(|(v, _)| v == 0.0));
        look.gone |= is("display", &["none"]) == Some(true) || styled("opacity").is_some_and(zero);
        look.hidden = is("visibility", &["hidden", "collapse"]).unwrap_or(look.hidden);
        look.fill = styled("fill").map_or(look.fill, |v| !is_clear(v));
        look.stroke = styled("stroke").map_or(look.stroke, |v| !is_clear(v));
        look.thin = styled("stroke-width").map_or(look.thin, zero);
        look.fill &= !styled("fill-opacity").is_some_and(zero);
        look.stroke &= !styled("stroke-opacity").is_some_and(zero);
        // A line has no inside to fill.
        let seen = look.fill && name != "line" || look.stroke && !look.thin;
        if SHAPES.contains(&name) && (look.gone || look.hidden || !seen) {
            self.hidden += 1;
        }
        self.cut |= ["clip-path", "mask"].iter().any(|key| styled(key).is_some_and(|v| v != "none"));
        if style.is_unread() {
            self.unread.insert(i);
        }
        let transform = e.get("transform").map(str::trim).filter(|t| !t.is_empty());
        let none = |v: &str| v.eq_ignore_ascii_case("none");
        let moved = ["rotate", "translate"].iter().any(|key| style.get(key).is_some_and(|v| !none(v) && !zero(v)))
            || style.get("scale").is_some_and(|v| !none(v) && v != "1");
        let other = |v: &str| transform.map_or(!none(v), |is| is != v);
        if name == "svg" && transform.is_some() || moved || style.get("transform").is_some_and(other) {
            return self.otherwise(
                "it has its transform in a style, or is an <svg> with one",
                "Give the transform to a <g> round it, as an attribute.",
            );
        }
        let own = transform.map(|text| self.transform(text)).transpose()?;
        // Where that is counts for nothing if it only moves.
        let turned = own.is_some_and(|own| own.of[..4] != Matrix::ONE.of[..4]);
        if turned && is("transform-box", &["view-box"]) == Some(false) {
            self.unread.insert(i);
        }
        if turned && styled("transform-origin").is_some_and(|v| !zero(v)) {
            return self.otherwise(
                "it has a transform-origin",
                "Write it into the transform: a translate to it in front, and one back at the end.",
            );
        }
        let places: &[&str] = match name {
            "circle" => &["cx", "cy", "r"],
            "ellipse" => &["cx", "cy", "rx", "ry"],
            "rect" => &["x", "y", "width", "height", "rx", "ry"],
            "path" => &["d"],
            "use" => &["x", "y"],
            _ => &[],
        };
        let px = |v: &'_ str| v.trim().trim_end_matches("px").to_owned();
        if let Some(key) = places.iter().find(|key| style.get(key).is_some_and(|v| Some(px(v)) != e.get(key).map(px))) {
            return self.otherwise(&format!("its {key} is in a style"), "Write it as an attribute.");
        }
        let m = own.map_or(m, |own| m * own);
        if m.area().abs() <= 1e-12 * m.way(v2(1.0, 0.0)).len() * m.way(v2(0.0, 1.0)).len() {
            return Ok(());
        }
        match name {
            "svg" | "g" | "switch" => {
                if i > 0 && name == "svg" {
                    let moved = self.length(e, "x")? != 0.0 || self.length(e, "y")? != 0.0;
                    if moved || e.get("viewBox").is_some() {
                        return self.otherwise(
                            "it is inside another one, with a place or a viewBox of its own",
                            "Make it a <g> with a transform.",
                        );
                    }
                }
                if name == "switch" && e.children.iter().filter(|c| drawable(&file[**c].name)).count() > 1 {
                    return self.otherwise("only one of what is in it is meant to be seen", "Leave only that one.");
                }
                e.children.iter().try_for_each(|c| self.element(*c, m, look, i, deep + 1))
            }
            "use" => self.reuse(e, m, look, up, deep),
            "line" => {
                self.here = v2(self.length(e, "x1")?, self.length(e, "y1")?);
                let to = v2(self.length(e, "x2")?, self.length(e, "y2")?);
                self.line(&m, to)
            }
            "polyline" | "polygon" => {
                let all = numbers(e.get("points").unwrap_or_default())?;
                let points: Vec<V2> = all.as_chunks::<2>().0.iter().map(|p| v2(p[0], p[1])).collect();
                let Some(first) = points.first() else { return Ok(()) };
                self.here = *first;
                let back = (name == "polygon").then_some(first);
                points[1..].iter().chain(back).try_for_each(|p| self.line(&m, *p))
            }
            "circle" => {
                let r = self.length(e, "r")?;
                self.round(e, &m, r, r, true)
            }
            "ellipse" => {
                let has = |key: &str| e.get(key).is_some_and(|v| v != "auto");
                if has("rx") != has("ry") {
                    return self.otherwise("it has one radius, which counts for both", "Give it an rx and an ry.");
                }
                let (rx, ry) = (self.length(e, "rx")?, self.length(e, "ry")?);
                self.round(e, &m, rx, ry, false)
            }
            "rect" => self.rect(e, &m),
            _ => self.path(e.get("d").unwrap_or_default(), &m),
        }
    }

    fn reuse(&mut self, e: &Element, m: Matrix, look: Look, up: usize, deep: usize) -> Drawn {
        let Some(link) = e.get("xlink:href") else {
            self.skip("<use> without an xlink:href", e.line);
            return Ok(());
        };
        let id = link.strip_prefix('#').unwrap_or_default();
        let found = self.targets.beside.get(&(up, id)).or_else(|| self.targets.in_defs.get(&(up, id)));
        let found = found.or_else(|| self.targets.in_defs.get(&(0, id))).copied();
        let seen = |i: &usize| self.file[*i].name != "symbol";
        let Some(target) = found.filter(|_| !id.is_empty()).filter(seen) else {
            self.skip("<use> of what is neither beside it nor straight in <defs>", e.line);
            return Ok(());
        };
        let by = v2(self.length(e, "x")?, self.length(e, "y")?);
        if m.way(by).dist(by) * PX * self.scale.abs() > SEEN {
            return self.otherwise(
                "it has an x or y, and something round it turns or scales",
                "Write x and y as a translate(x y) at the end of its transform.",
            );
        }
        if self.within.contains(&target) {
            return Err(Halt::Refused(too_much()));
        }
        self.within.push(target);
        self.element(target, Matrix::plain([1.0, 0.0, 0.0, 1.0, by.x, by.y]) * m, look, up, deep + 1)?;
        self.within.pop();
        Ok(())
    }

    /// The value of an attribute in px. Without one it is nothing.
    fn length(&self, e: &Element, name: &str) -> Drawn<f64> {
        let Some(text) = e.get(name) else { return Ok(0.0) };
        let (value, unit) = number(text).ok_or(Halt::Stop)?;
        Ok(value
            * match unit {
                "" | "px" => 1.0,
                "in" => 96.0,
                "cm" => 1.0 / PX,
                "mm" => 0.1 / PX,
                _ if unit.starts_with("em") || unit.starts_with("ex") => return Err(Halt::Stop),
                _ => {
                    return self.otherwise(
                        &format!("its {name} is in a unit that Fusion takes for another"),
                        "Write it without a unit, or in px, in, cm or mm.",
                    );
                }
            })
    }

    fn transform(&self, text: &str) -> Drawn<Matrix> {
        let mut out = Matrix::ONE;
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let parts = rest.split_once('(').and_then(|(name, rest)| Some((name.trim(), rest.split_once(')')?)));
            let Some((name, (inside, after))) = parts else { return self.no_transform() };
            let v = numbers(inside)?;
            let mut one = Matrix::ONE;
            match (name, &v[..]) {
                ("translate", [x]) => one.of[4] = *x,
                ("translate", [x, y]) => (one.of[4], one.of[5]) = (*x, *y),
                ("scale", [s]) => (one.of[0], one.of[3]) = (*s, *s),
                ("scale", [x, y]) => (one.of[0], one.of[3]) = (*x, *y),
                ("rotate", [a]) => one = Matrix::turn(*a, v2(0.0, 0.0)),
                ("rotate", [a, x, y]) => one = Matrix::turn(*a, v2(*x, *y)),
                ("skewX", [a]) => (one.of[2], one.skewed) = (a.to_radians().tan(), true),
                ("skewY", [a]) => (one.of[1], one.skewed) = (a.to_radians().tan(), true),
                ("matrix", [a, b, c, d, e, f]) => one.of = [*a, *b, *c, *d, *e, *f],
                _ => return self.no_transform(),
            }
            out = out * one;
            rest = after.trim_start_matches(|c: char| c == ',' || c.is_whitespace());
        }
        Ok(out)
    }

    fn no_transform<T>(&self) -> Drawn<T> {
        self.otherwise("its transform is no list of functions as SVG has them", "Write it as one matrix(a b c d e f).")
    }

    /// Where a point of the file is in the sketch.
    fn put(&self, m: &Matrix, p: V2) -> Drawn<V2> {
        let p = m.point(p);
        let at = self.at + v2(p.x, -p.y) * (PX * self.scale);
        if at.x.abs() < FAR && at.y.abs() < FAR { Ok(at) } else { self.unknown("so far out", "Move or scale it.") }
    }

    /// A point that ends can share from now on.
    fn point(&mut self, at: V2) -> (String, V2) {
        let id = self.sketch.fresh("p");
        self.sketch.points.push(Point { id: id.clone(), at: [at.x, at.y], fixed: true });
        let number = self.sketch.points.len();
        self.ends.entry(cell(at)).or_default().push((number, id.clone(), at));
        (id, at)
    }

    /// The first point that is near enough, or a new one.
    fn end(&mut self, at: V2) -> (String, V2) {
        let (x, y) = cell(at);
        let cells = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y)));
        let near = cells.filter_map(|c| self.ends.get(&c)).flatten().filter(|(_, _, p)| p.dist(at) < NEAR);
        match near.min_by_key(|(number, ..)| *number) {
            Some((_, id, p)) => (id.clone(), *p),
            None => self.point(at),
        }
    }

    fn add(&mut self, shape: Shape) -> Drawn {
        self.curves += 1;
        if self.curves > CURVES {
            return Err(Halt::Refused(too_much()));
        }
        let id = self.sketch.fresh("c");
        self.sketch.curves.push(Entity {
            id,
            turned: matches!(shape, Shape::Arc { .. } | Shape::Circle { .. }),
            shape,
            construction: false,
            fixed: true,
            projected: None,
            face: None,
            ahead: None,
            stands_in: false,
        });
        Ok(())
    }

    fn line(&mut self, m: &Matrix, to: V2) -> Drawn {
        let (a, b) = (self.put(m, self.here)?, self.put(m, to)?);
        if a.dist(b) < NEAR {
            return Ok(());
        }
        let (start, end) = (self.end(a).0, self.end(b).0);
        if start == end {
            return self.unknown("a line between ends that become one point", "Leave it out.");
        }
        self.here = to;
        self.add(Shape::Line { start, end })
    }

    /// A curve that is drawn towards one or two points between its ends.
    fn bend(&mut self, m: &Matrix, all: &[V2]) -> Drawn {
        let (first, last) = (all[0], all[all.len() - 1]);
        let (from, to) = (all[1] == first, all[all.len() - 2] == last);
        self.here = first;
        match all.len() {
            4 if from && to => {
                self.here = first;
                self.line(m, last)?;
                self.here = last;
                return Ok(());
            }
            3 if from || to => {
                return self.otherwise(
                    "the control point of a Q or T is on an end of its curve, so it is straight",
                    "Write it as a line, L.",
                );
            }
            _ if from || to => {
                return self.otherwise(
                    "a control point of a C or S is on an end of its curve",
                    "Move that control point by 0.001: an S that follows no C or S has its first one there.",
                );
            }
            _ => {}
        }
        let mut at = all.iter().map(|p| self.put(m, *p)).collect::<Drawn<Vec<V2>>>()?;
        let n = at.len() - 1;
        if first != last && at[0].dist(at[n]) < NEAR {
            return self.unknown("a curve that ends so near to its start", "Close it, or make it larger.");
        }
        let (start, end) = (self.end(at[0]), self.end(at[n]));
        if first != last && start.0 == end.0 {
            return self.unknown("a curve between ends that become one point", "Leave it out.");
        }
        (at[0], at[n]) = (start.1, end.1);
        if at.windows(2).all(|w| w[0].dist(w[1]) < 1e-9) {
            return self.unknown("a curve of no length", "Leave it out.");
        }
        let mut points = vec![start.0];
        for p in &at[1..n] {
            // No end can share it, as the sketch does not show it.
            let id = self.sketch.fresh("p");
            self.sketch.points.push(Point { id: id.clone(), at: [p.x, p.y], fixed: true });
            points.push(id);
        }
        points.push(end.0);
        self.here = last;
        self.add(Shape::ControlSpline { points, degree: n, knots: Vec::new() })
    }

    /// Refuses to draw something round where Fusion keeps it round and the file does not.
    fn stays_round(&self, m: &Matrix, r: f64) -> Drawn {
        let (x, y) = (m.way(v2(1.0, 0.0)), m.way(v2(0.0, 1.0)));
        let off = (x.len() - y.len()).abs().max(x.dot(y).abs() / x.len());
        if off * r * PX * self.scale.abs() > SEEN {
            return self.otherwise(
                "it is round, and stretched or slanted by a transform",
                "Turn it into a path of curves (C), or scale both ways by the same amount. A circle that is only stretched can be an <ellipse>.",
            );
        }
        Ok(())
    }

    fn round(&mut self, e: &Element, m: &Matrix, rx: f64, ry: f64, circle: bool) -> Drawn {
        let c = v2(self.length(e, "cx")?, self.length(e, "cy")?);
        if rx <= 0.0 || ry <= 0.0 {
            return Ok(());
        }
        let (centre, x, y) = (self.put(m, c)?, self.put(m, c + v2(rx, 0.0))?, self.put(m, c + v2(0.0, ry))?);
        let (major, minor) = (x - centre, y.dist(centre));
        if circle {
            self.stays_round(m, rx)?;
        } else if (y - centre).dot(major).abs() / major.len() > SEEN {
            return self.otherwise("it is slanted by a transform", "Turn it into a path of curves (C).");
        }
        if major.len() < NEAR || minor < NEAR {
            return self.unknown("something round that is so small", "Leave it out.");
        }
        // Where a circle starts is to the right of its centre, however it is turned.
        self.end(if circle { centre + v2(major.len(), 0.0) } else { x });
        let (centre, c) = self.point(centre);
        if circle {
            return self.add(Shape::Circle { centre, radius: major.len() });
        }
        // In a mirrored one Fusion has the second axis on the other side.
        let minor = if m.area() < 0.0 { -minor } else { minor };
        let across = major.left().unit() * minor;
        let ends = [-major, major, across, -across].map(|d| {
            let (id, p) = (self.sketch.fresh("p"), c + d);
            self.sketch.points.push(Point { id: id.clone(), at: [p.x, p.y], fixed: true });
            id
        });
        self.add(Shape::Ellipse { centre, ends, major: [major.x, major.y], minor })
    }

    fn rect(&mut self, e: &Element, m: &Matrix) -> Drawn {
        let (x, y) = (self.length(e, "x")?, self.length(e, "y")?);
        let (w, h) = (self.length(e, "width")?, self.length(e, "height")?);
        if w <= 0.0 || h <= 0.0 {
            return self.otherwise("it has no width or no height above zero, so it is not seen", "Leave it out.");
        }
        let one = |name: &str, other: &str| self.length(e, if e.get(name).is_some() { name } else { other });
        let (rx, ry) = (one("rx", "ry")?, one("ry", "rx")?);
        if rx < 0.0 || ry < 0.0 {
            return self.otherwise("its rx or ry is below zero", "Leave that out.");
        }
        let (rx, ry) = (rx.min(w * 0.5), ry.min(h * 0.5));
        if rx == 0.0 || ry == 0.0 {
            self.here = v2(x, y);
            return [v2(x + w, y), v2(x + w, y + h), v2(x, y + h), v2(x, y)]
                .into_iter()
                .try_for_each(|p| self.line(m, p));
        }
        if (rx - ry).abs() > ROUND {
            return self.otherwise(
                "its corners are parts of an ellipse, with an rx that is not the ry",
                "Give it one radius that is at most half its width and half its height, or make it a path.",
            );
        }
        let (r, b) = (x + w, y + h);
        self.here = v2(x + rx, y);
        for (line, arc) in [
            (v2(r - rx, y), v2(r, y + ry)),
            (v2(r, b - ry), v2(r - rx, b)),
            (v2(x + rx, b), v2(x, b - ry)),
            (v2(x, y + ry), v2(x + rx, y)),
        ] {
            self.line(m, line)?;
            self.here = line;
            self.arc(&Matrix::plain(m.of), Bow { rx, ry, turned: FRAC_PI_4, large: false, sweep: true }, arc)?;
        }
        Ok(())
    }

    fn arc(&mut self, m: &Matrix, bow: Bow, to: V2) -> Drawn {
        let from = self.here;
        if to == from {
            return Ok(());
        }
        if bow.rx == 0.0 || bow.ry == 0.0 {
            return self.line(m, to);
        }
        if m.skewed {
            return self
                .unknown("an arc under a skewX or skewY", "Turn it into curves (C) in the program that drew it.");
        }
        let oval = bow.between(from, to);
        let circle = (oval.rx - oval.ry).abs() <= ROUND;
        let (a, b, c) = (self.put(m, from)?, self.put(m, to)?, self.put(m, oval.c)?);
        if a.dist(b) < NEAR {
            return self.unknown("an arc that ends so near to its start", "Leave it out, or draw it as a <circle>.");
        }
        if oval.rx.min(oval.ry) * m.area().abs().sqrt() * PX * self.scale.abs() < NEAR {
            return self.unknown("something round that is so small", "Leave it out.");
        }
        // Fusion has all of them run to the right, as seen in the sketch.
        let left = (oval.turn < 0.0) != (m.area() < 0.0);
        let (a, b) = if left { (b, a) } else { (a, b) };
        let whole = PX * self.scale;
        if circle {
            self.stays_round(m, oval.rx)?;
            let b = c + (b - c).unit() * a.dist(c);
            let (start, end) = (self.held(a)?, self.held(b)?);
            let centre = self.point(c).0;
            self.here = to;
            // An arc of a sketch runs to the left.
            return self.add(Shape::Arc { centre, start: end, end: start });
        }
        let r = oval.rx.max(oval.ry);
        let off = [v2(1.0, 0.0), v2(0.0, 1.0)].map(|p| m.way(p).dist(p));
        if (off[0] + off[1]) * r * whole.abs() > SEEN {
            return self.otherwise(
                "it has an arc with two radii, and a transform that does more than move it",
                "Turn it into curves (C), or put the transform into its numbers.",
            );
        }
        let half = (oval.turn.abs() - PI).abs() < 1e-6;
        if half && (*m != Matrix::ONE || bow.turned != 0.0 || !bow.sweep) {
            return self.unknown(
                "half an ellipse, which an arc with too small radii becomes, if it is turned, moved or runs to the left",
                "Make two arcs of it, or turn it into curves (C).",
            );
        }
        let (sin, cos) = bow.turned.sin_cos();
        let (major, minor) = (v2(cos, -sin) * (oval.rx * whole), v2(-sin, -cos) * (oval.ry * whole));
        let on = |p: V2| {
            let d = p - c;
            let u = (d.dot(minor) / minor.dot(minor)).atan2(d.dot(major) / major.dot(major));
            c + major * u.cos() + minor * u.sin()
        };
        let (start, end) = (self.held(on(a))?, self.held(on(b))?);
        let centre = self.point(c).0;
        self.here = to;
        self.add(Shape::EllipseArc { centre, start, end, major: [major.x, major.y], minor: -minor.len() })
    }

    /// An end of an arc, which has to be where it is.
    fn held(&mut self, at: V2) -> Drawn<String> {
        let (id, p) = self.end(at);
        if p.dist(at) > 1e-6 {
            return self.unknown(
                "an arc with an end that is close to another point and not on it",
                "Let them meet exactly, or put 0.01 mm between them.",
            );
        }
        Ok(id)
    }

    fn path(&mut self, d: &str, m: &Matrix) -> Drawn {
        let mut data = Data { rest: d };
        // In `here` is where the last curve ended, which lines that were left out do not change.
        let (mut at, mut start) = (v2(0.0, 0.0), v2(0.0, 0.0));
        let (mut command, mut first) = (None, true);
        // The last control point, and whether it is one of a C or a Q.
        let mut control: Option<(char, V2)> = None;
        let single = |v: f64| f64::from(v as f32);
        loop {
            data.space();
            let Some(next) = data.rest.chars().next() else { return Ok(()) };
            if next.is_ascii_alphabetic() {
                command = Some(next);
                data.rest = &data.rest[1..];
            }
            let Some(given) = command.filter(|c| !first || matches!(c, 'M' | 'm')) else { return self.broken() };
            first = false;
            let from = if given.is_ascii_lowercase() { at } else { v2(0.0, 0.0) };
            let kind = given.to_ascii_uppercase();
            let mut v = [0.0; 7];
            let takes = match kind {
                'Z' => 0,
                'H' | 'V' => 1,
                'M' | 'L' | 'T' => 2,
                'S' | 'Q' => 4,
                'C' => 6,
                'A' => 7,
                _ => return self.broken(),
            };
            for (i, v) in v.iter_mut().enumerate().take(takes) {
                let value = if kind == 'A' && (i == 3 || i == 4) { data.flag() } else { data.number() };
                *v = match value {
                    Ok(value) => single(value),
                    Err(Unread::Against) => {
                        return self.unknown(
                            "an arc with its flags written against what follows",
                            "Write a space after each flag. SVGO does with its noSpaceAfterFlags off.",
                        );
                    }
                    Err(Unread::Broken) => return self.broken(),
                };
            }
            let p = |i: usize| v2(single(from.x + v[i]), single(from.y + v[i + 1]));
            let mirrored = |of: char| match control {
                Some((is, c)) if is == of => at * 2.0 - c,
                _ => at,
            };
            let mut next = None;
            match kind {
                'M' => {
                    (at, start) = (p(0), p(0));
                    self.here = at;
                    command = Some(if given == 'm' { 'l' } else { 'L' });
                }
                'Z' => {
                    self.line(m, start)?;
                    (at, self.here, command) = (start, start, None);
                }
                'L' | 'H' | 'V' => {
                    at = match kind {
                        'H' => v2(single(from.x + v[0]), at.y),
                        'V' => v2(at.x, single(from.y + v[0])),
                        _ => p(0),
                    };
                    self.line(m, at)?;
                }
                'C' | 'S' => {
                    let (one, i) = if kind == 'C' { (p(0), 2) } else { (mirrored('C'), 0) };
                    let (two, to) = (p(i), p(i + 2));
                    self.bend(m, &[at, one, two, to])?;
                    (at, next) = (to, Some(('C', two)));
                }
                'Q' | 'T' => {
                    let (one, i) = if kind == 'Q' { (p(0), 2) } else { (mirrored('Q'), 0) };
                    self.bend(m, &[at, one, p(i)])?;
                    (at, next) = (p(i), Some(('Q', one)));
                }
                _ => {
                    let bow = Bow {
                        rx: v[0].abs(),
                        ry: v[1].abs(),
                        turned: v[2].to_radians(),
                        large: v[3] != 0.0,
                        sweep: v[4] != 0.0,
                    };
                    let to = p(5);
                    self.arc(m, bow, to)?;
                    at = to;
                }
            }
            control = next;
        }
    }

    fn broken<T>(&self) -> Drawn<T> {
        self.unknown("path data that breaks off, or has more in it than commands and numbers", "Mend its d.")
    }
}

fn too_much() -> Failure {
    let message = format!(
        "The SVG file has too much to draw or too many styles, or uses its elements too many times. {CURVES} curves are the most."
    );
    Failure::new("LIMIT", message).hint("Leave out what the sketch does not need, or simplify its paths.")
}

/// Whether a paint shows nothing.
fn is_clear(paint: &str) -> bool {
    let paint = paint.to_ascii_lowercase();
    let alpha = paint.starts_with("rgba(") || paint.starts_with("hsla(");
    let last = paint.trim_end_matches(')').rsplit(',').next().and_then(|v| number(v.trim()));
    paint == "none" || paint == "transparent" || alpha && last.is_some_and(|(v, _)| v == 0.0)
}

fn cell(p: V2) -> (i64, i64) {
    ((p.x / NEAR).floor() as i64, (p.y / NEAR).floor() as i64)
}

/// The number at the start of a text, and what follows it.
fn number(text: &str) -> Option<(f64, &str)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let sign = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(sign);
    let mut end = sign + whole;
    let mut any = whole > 0;
    if bytes.get(end) == Some(&b'.') {
        let part = digits(end + 1);
        any |= part > 0;
        end += 1 + part;
    }
    if !any {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let power = digits(end + 1 + sign);
        if power > 0 {
            end += 1 + sign + power;
        }
    }
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// The numbers of a list, where Fusion stops at anything else.
fn numbers(text: &str) -> Drawn<Vec<f64>> {
    let mut data = Data { rest: text };
    let mut out = Vec::new();
    loop {
        data.space();
        if data.rest.is_empty() {
            return Ok(out);
        }
        out.push(data.number().map_err(|_| Halt::Stop)?);
    }
}

/// Why there is no number.
enum Unread {
    Broken,
    /// Something is written against a flag.
    Against,
}

/// The numbers and commands of a path that are still to be read.
struct Data<'a> {
    rest: &'a str,
}

impl Data<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r', ',']);
    }

    fn number(&mut self) -> Result<f64, Unread> {
        self.space();
        let (value, rest) = number(self.rest).ok_or(Unread::Broken)?;
        self.rest = rest;
        Ok(value)
    }

    /// A 0 or 1 that stands alone.
    fn flag(&mut self) -> Result<f64, Unread> {
        self.space();
        let value = f64::from(u8::from(self.rest.starts_with('1')));
        self.rest = self.rest.strip_prefix(['0', '1']).ok_or(Unread::Broken)?;
        if self.rest.starts_with([' ', '\t', '\n', '\r', ',']) { Ok(value) } else { Err(Unread::Against) }
    }
}

/// The transform of the file from an element to the whole.
#[derive(Clone, Copy, PartialEq)]
struct Matrix {
    of: [f64; 6],
    /// Whether it has a skew by that name.
    skewed: bool,
}

impl Matrix {
    const ONE: Matrix = Matrix::plain([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    const fn plain(of: [f64; 6]) -> Matrix {
        Matrix { of, skewed: false }
    }

    fn turn(degrees: f64, c: V2) -> Matrix {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Matrix::plain([cos, sin, -sin, cos, c.x - cos * c.x + sin * c.y, c.y - sin * c.x - cos * c.y])
    }

    /// How far and to which side it moves something that is that far away.
    fn way(&self, p: V2) -> V2 {
        let [a, b, c, d, ..] = self.of;
        v2(a * p.x + c * p.y, b * p.x + d * p.y)
    }

    fn point(&self, p: V2) -> V2 {
        self.way(p) + v2(self.of[4], self.of[5])
    }

    fn area(&self) -> f64 {
        self.of[0] * self.of[3] - self.of[1] * self.of[2]
    }
}

impl std::ops::Mul for Matrix {
    type Output = Matrix;

    /// First the other, then this one.
    fn mul(self, other: Matrix) -> Matrix {
        let [a, b, c, d, e, f] = other.of;
        let (x, y, o) = (self.way(v2(a, b)), self.way(v2(c, d)), self.point(v2(e, f)));
        Matrix { of: [x.x, x.y, y.x, y.y, o.x, o.y], skewed: self.skewed || other.skewed }
    }
}

/// An arc as a path has it.
struct Bow {
    rx: f64,
    ry: f64,
    turned: f64,
    large: bool,
    sweep: bool,
}

struct Oval {
    c: V2,
    rx: f64,
    ry: f64,
    /// By how much it goes round, below zero to the left as the file is seen.
    turn: f64,
}

impl Bow {
    /// As the SVG specification has it: radii that are too small grow until they fit.
    fn between(&self, from: V2, to: V2) -> Oval {
        let (sin, cos) = self.turned.sin_cos();
        let (mut rx, mut ry) = (self.rx, self.ry);
        let d = (from - to) * 0.5;
        let (x, y) = (cos * d.x + sin * d.y, -sin * d.x + cos * d.y);
        let reach = (x / rx).powi(2) + (y / ry).powi(2);
        if reach > 1.0 {
            (rx, ry) = (rx * reach.sqrt(), ry * reach.sqrt());
        }
        let across = (rx * y).powi(2) + (ry * x).powi(2);
        let k = (((rx * ry).powi(2) - across).max(0.0) / across).sqrt();
        let k = if self.large == self.sweep { -k } else { k };
        let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
        let (start, end) = (((y - cy) / ry).atan2((x - cx) / rx), ((-y - cy) / ry).atan2((-x - cx) / rx));
        let turn = (end - start).rem_euclid(TAU);
        let turn = if self.sweep { turn } else { turn - TAU };
        let c = v2(cos * cx - sin * cy, sin * cx + cos * cy) + (from + to) * 0.5;
        Oval { c, rx, ry, turn }
    }
}

/// What Fusion 2707.1.38 made of such files, and what it left out of them.
#[cfg(test)]
mod tests {
    use mahito_model::doc::PlaneRef;

    use super::*;

    fn read(file: &[u8]) -> Got<(Sketch, Vec<String>)> {
        let mut sketch = Sketch::new(PlaneRef::Origin("XY".into()));
        let notes = import(&mut sketch, file, v2(0.0, 0.0), 1.0)?;
        Ok((sketch, notes))
    }

    fn drawn(inside: &str) -> Got<(Sketch, Vec<String>)> {
        read(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="x">{inside}</svg>"#).as_bytes())
    }

    /// The curves in words, with where they are in mm.
    fn told(sketch: &Sketch) -> Vec<String> {
        let mm = |v: f64| (v * 1e4).round() / 1e3 + 0.0;
        let at = |id: &String| format!(" {},{}", mm(sketch.at(id).x), mm(sketch.at(id).y));
        let all = |ids: &[&String]| ids.iter().map(|id| at(id)).collect::<String>();
        let one = |c: &Entity| match &c.shape {
            Shape::Line { start, end } => format!("line{}", all(&[start, end])),
            Shape::Circle { centre, radius } => format!("circle{} {}", at(centre), mm(*radius)),
            Shape::Arc { centre, start, end } => format!("arc{}", all(&[centre, start, end])),
            Shape::Ellipse { centre, major, minor, .. } => {
                format!("ellipse{} {},{} {}", at(centre), mm(major[0]), mm(major[1]), mm(*minor))
            }
            Shape::EllipseArc { centre, start, end, major, minor } => {
                let round = all(&[centre, start, end]);
                format!("ellipsearc{round} {},{} {}", mm(major[0]), mm(major[1]), mm(*minor))
            }
            Shape::ControlSpline { points, degree, .. } => {
                format!("spline {degree}{}", all(&points.iter().collect::<Vec<_>>()))
            }
            Shape::Spline { .. } => "fitted".into(),
        };
        assert!(sketch.curves.iter().all(|c| c.fixed) && sketch.points.iter().all(|p| p.fixed));
        sketch.curves.iter().map(one).collect()
    }

    #[test]
    fn a_file_is_drawn_as_fusion_draws_it() {
        // 96 is 25.4 mm. What is lower in the file is lower in the sketch, where y goes up.
        for (inside, want) in [
            (r#"<line x2="96" y2="48"/>"#, &["line 0,0 25.4,-12.7"][..]),
            (r#"<line x2="1in" y2="2.5mm"/><line x1="1cm" x2="96px"/>"#, &["line 0,0 25.4,-2.5", "line 10,0 25.4,0"]),
            (r#"<polyline points="0,0 96,0 96,96 7"/>"#, &["line 0,0 25.4,0", "line 25.4,0 25.4,-25.4"]),
            (
                r#"<polygon points="0 0 96 0 96 96"/>"#,
                &["line 0,0 25.4,0", "line 25.4,0 25.4,-25.4", "line 25.4,-25.4 0,0"],
            ),
            (
                r#"<rect width="96" height="96" rx="24"/>"#,
                &[
                    "line 6.35,0 19.05,0",
                    "arc 19.05,-6.35 25.4,-6.35 19.05,0",
                    "line 25.4,-6.35 25.4,-19.05",
                    "arc 19.05,-19.05 19.05,-25.4 25.4,-19.05",
                    "line 19.05,-25.4 6.35,-25.4",
                    "arc 6.35,-19.05 0,-19.05 6.35,-25.4",
                    "line 0,-19.05 0,-6.35",
                    "arc 6.35,-6.35 6.35,0 0,-6.35",
                ],
            ),
            (r#"<circle cx="96" r="48"/>"#, &["circle 25.4,0 12.7"]),
            (r#"<ellipse cy="96" rx="24" ry="48"/>"#, &["ellipse 0,-25.4 6.35,0 12.7"]),
            (r#"<ellipse cy="96" rx="24" ry="48" transform="scale(1 -1)"/>"#, &["ellipse 0,25.4 6.35,0 -12.7"]),
            (r#"<path d="M0 0H96e7" transform="scale(1e-7)"/>"#, &["line 0,0 25.4,0"]),
            (
                r#"<path d="M0 0C0 48 96 48 96 0s96-48 96 0"/>"#,
                &["spline 3 0,0 0,-12.7 25.4,-12.7 25.4,0", "spline 3 25.4,0 25.4,12.7 50.8,12.7 50.8,0"],
            ),
            (
                r#"<path d="m0,0q48,48 96,0T192,0"/>"#,
                &["spline 2 0,0 12.7,-12.7 25.4,0", "spline 2 25.4,0 38.1,12.7 50.8,0"],
            ),
            (
                r#"<path d="M0 0H96V96h-96zm48 48.5.5-.5"/>"#,
                &[
                    "line 0,0 25.4,0",
                    "line 25.4,0 25.4,-25.4",
                    "line 25.4,-25.4 0,-25.4",
                    "line 0,-25.4 0,0",
                    "line 12.7,-12.832 12.832,-12.7",
                ],
            ),
            // To the left and to the right, and one that is too small and grows to a half.
            (r#"<path d="M96 0A96 96 0 0 1 0 96"/>"#, &["arc 0,0 0,-25.4 25.4,0"]),
            (r#"<path d="M0 96A96 96 0 0 0 96 0"/>"#, &["arc 0,0 0,-25.4 25.4,0"]),
            (r#"<path d="M0 0A1 1 0 0 1 96 0"/>"#, &["arc 12.7,0 25.4,0 0,0"]),
            (r#"<path d="M0 0A96 48 0 0 1 96 48"/>"#, &["ellipsearc 0,-12.7 0,0 25.4,-12.7 25.4,0 -12.7"]),
            (
                r#"<g transform="translate(96) rotate(90)"><path d="M0 0H96" transform="scale(2 7)"/></g>"#,
                &["line 25.4,0 25.4,-50.8"],
            ),
            (r#"<g transform="skewX(45)"><path d="M0 0V96"/></g>"#, &["line 0,0 25.4,-25.4"]),
            (
                r##"<use xlink:href="#a" x="96"/><defs><path id="a" d="M0 0v96"/><circle r="9"/></defs>"##,
                &["line 25.4,0 25.4,-25.4"],
            ),
        ] {
            let (sketch, _) = drawn(inside).unwrap_or_else(|e| panic!("{inside}: {} {}", e.code, e.message));
            assert_eq!(told(&sketch), want, "{inside}");
        }
    }

    #[test]
    fn ends_that_meet_are_one_point() {
        let points = |inside: &str| drawn(inside).unwrap().0.points.len() - 1;
        assert_eq!(points(r#"<path d="M0 0H96V96Z"/><path d="M0 0H-96"/>"#), 4);
        // 0.98e-4 cm apart, and 1.02e-4.
        assert_eq!(points(r#"<path d="M0 0H96"/><path d="M0 .0037V96"/>"#), 3);
        assert_eq!(points(r#"<path d="M0 0H96"/><path d="M0 .00386V96"/>"#), 4);
        // Too short to be drawn, and all of them together are not.
        assert_eq!(drawn(&format!(r#"<path d="M0 0{}"/>"#, "h.001".repeat(100))).unwrap().0.curves.len(), 25);
        // The centre of a circle, and where it starts.
        assert_eq!(points(r#"<circle r="96"/>"#), 2);
    }

    #[test]
    fn what_fusion_draws_otherwise_or_by_no_rule_is_refused() {
        for (inside, code, says) in [
            (r#"<g transform="scale(2 1)"><circle r="9"/></g>"#, "MODEL_ERROR", "stretched or slanted"),
            (r#"<ellipse rx="9" ry="5" transform="matrix(1 0 .5 1 0 0)"/>"#, "MODEL_ERROR", "slanted"),
            (r#"<path transform="rotate(9)" d="M0 0A96 48 0 0 1 96 48"/>"#, "MODEL_ERROR", "more than move it"),
            (r#"<rect width="96" height="48" rx="12" ry="6"/>"#, "MODEL_ERROR", "not the ry"),
            (r#"<path d="M0 0C0 0 9 9 9 0"/>"#, "MODEL_ERROR", "on an end"),
            (r#"<path d="M0 0T96 0"/>"#, "MODEL_ERROR", "on an end"),
            (r#"<line x2="5pc"/>"#, "MODEL_ERROR", "x2 is in a unit"),
            (
                r##"<path id="a" d="M0 0H9"/><g transform="scale(2)"><path id="b" d="M0 0H9"/><use xlink:href="#b" x="9"/></g>"##,
                "MODEL_ERROR",
                "x or y",
            ),
            (r#"<svg x="9"><path d="M0 0H9"/></svg>"#, "MODEL_ERROR", "inside another one"),
            (r#"<style>.t{transform:translate(9px)}</style><circle class="t" r="9"/>"#, "MODEL_ERROR", "in a style"),
            (r#"<path transform="scale(2)" style="transform:scale(3)" d="M0 0H9"/>"#, "MODEL_ERROR", "in a style"),
            (r#"<path style="rotate:9deg" d="M0 0H9"/>"#, "MODEL_ERROR", "in a style"),
            (r#"<path transform="scale(2)" transform-origin="9 9" d="M0 0H9"/>"#, "MODEL_ERROR", "transform-origin"),
            (
                r#"<path transform="rotate(9)" style="transform-origin:center" d="M0 0H9"/>"#,
                "MODEL_ERROR",
                "transform-origin",
            ),
            (r#"<path style="/* a */transform:scale(2)" d="M0 0H9"/>"#, "MODEL_ERROR", "in a style"),
            (r#"<path style="-webkit-transform:scale(2)" d="M0 0H9"/>"#, "MODEL_ERROR", "in a style"),
            (r#"<style>.a{TRANSFORM:scale(2)}</style><path class="a" d="M0 0H9"/>"#, "MODEL_ERROR", "in a style"),
            (
                r#"<style>.b{content:"}"}.a{transform:scale(2)}</style><path class="a" d="M0 0H9"/>"#,
                "MODEL_ERROR",
                "in a style",
            ),
            (
                r#"<svg:style>g g>.a{transform:scale(2)}</svg:style><g><g><path class="a" d="M0 0H9"/></g></g>"#,
                "MODEL_ERROR",
                "in a style",
            ),
            (r#"<circle style="r:9px"/>"#, "MODEL_ERROR", "its r is in a style"),
            (r#"<ellipse rx="9"/>"#, "MODEL_ERROR", "one radius"),
            (r#"<text>ma</text>"#, "NEEDS_FUSION", "text"),
            (r#"<path d="M0 0A9 9 0 019 9"/>"#, "NEEDS_FUSION", "flags"),
            (r#"<path d="M0 0L9"/>"#, "NEEDS_FUSION", "path data"),
            (r#"<path transform="skewX(9)" d="M0 0A9 9 0 0 1 9 9"/>"#, "NEEDS_FUSION", "skewX"),
            (r#"<path d="M0 0A96 48 0 0 0 192 0"/>"#, "NEEDS_FUSION", "half an ellipse"),
            (r#"<path d="M0 0H1e9"/>"#, "NEEDS_FUSION", "so far out"),
        ] {
            let e = drawn(&format!("\n{inside}")).err().unwrap_or_else(|| panic!("{inside} is drawn"));
            assert_eq!(e.code, code, "{inside}: {}", e.message);
            assert!(e.message.contains(says) && e.message.contains("on line 2") && e.hint.is_some(), "{}", e.message);
        }
    }

    #[test]
    fn what_fusion_leaves_out_without_a_word_is_told() {
        let line = r#"<path d="M0 0H9"/>"#;
        for (inside, curves, says) in [
            (String::new(), 0, "Nothing in the file"),
            (format!(r#"{line}<circle r="3em"/>{line}"#), 1, "Reading stopped at the <circle> on line 1"),
            (format!("<a>{line}</a><image/>{line}"), 1, "1 <a> with all in it (line 1), 1 <image> (line 1)"),
            (format!(r##"<g id="a">{line}</g><use href="#a"/>"##), 1, "1 <use> without an xlink:href"),
            (format!(r##"<symbol id="a">{line}</symbol><use xlink:href="#a"/>{line}"##), 1, "1 <use> of what"),
            (format!(r#"<g style="display: none">{line}</g>"#), 1, "The file hides some"),
            (format!(r#"<g style="display:none !important">{line}{line}</g>"#), 2, "2 of its shapes"),
            (
                format!(r#"<g stroke="red" fill="none">{line}<path stroke="none" d="M0 0H9"/></g>"#),
                2,
                "1 of its shapes",
            ),
            (
                format!(
                    "<style>/* */ @media print {{ * {{ fill: red }} }} .h, #b {{ display: none }}</style><g class='g h'>{line}</g>"
                ),
                1,
                "1 of its shapes",
            ),
            (
                "<style><![CDATA[g .c{clip-path:url(#a)}]]></style><path class='c' d='M0 0H9'/><g><path class='c' d='M0 0H9'/></g>".to_owned(),
                2,
                "clip-path",
            ),
            (format!(r#"<g opacity="0.0">{line}</g><g fill-opacity="0">{line}</g>"#), 2, "2 of its shapes"),
            (format!(r#"<g clip-path="url(#a)">{line}</g>"#), 1, "clip-path"),
            (format!(r#"<g style="display:NONE!IMPORTANT;display:inline">{line}</g>"#), 1, "1 of its shapes"),
            (format!(r#"<g fill="rgba(0, 0, 0, 0.0)">{line}</g>"#), 1, "1 of its shapes"),
            (format!(r#"<g fill="none" stroke="red" stroke-width="0">{line}</g>"#), 1, "1 of its shapes"),
            (r#"<line x2="9"/>"#.to_owned(), 1, "1 of its shapes"),
            (r#"<path style="display:var(--s)" d="M0 0H9"/>"#.to_owned(), 1, "does not follow"),
            (r#"<path style="-ms-transform:scale(2)" d="M0 0H9"/>"#.to_owned(), 1, "the file: <path> on line 1."),
            (r#"<path transform="rotate(9)" style="transform-box:fill-box" d="M0 0H9"/>"#.to_owned(), 1, "does not follow"),
        ] {
            let (sketch, notes) = drawn(&inside).unwrap();
            assert_eq!(sketch.curves.len(), curves, "{inside}");
            assert!(notes.len() == 1 && notes[0].contains(says), "{inside}: {notes:?}");
        }
        // Rules that are not followed, and those that move nothing here.
        let styled =
            |style: &str| drawn(&format!(r#"{style}<g/><g><path class="a" id="1a" d="M0 0H9"/></g>"#)).unwrap().1;
        for rule in [
            "@media screen{.a{transform:scale(2)}}",
            "@media all{.a{display:none}}",
            "@supports (display:block){.a{transform:scale(2)}}",
            r#"[class="a"]{transform:scale(2)}"#,
            "path[id=a]{r:9px}",
            "path:first-of-type{-moz-transform:scale(2)}",
            "g+.a{VISIBILITY:hidden}",
            "g{.a{transform:scale(2)}}",
            r"#\31 a{transform:scale(2)}",
        ] {
            let notes = styled(&format!("<style>{rule}</style>"));
            assert!(notes.len() == 1 && notes[0].ends_with("the file: <style> on line 1."), "{rule}: {notes:?}");
        }
        for style in [
            "<style>@media print{.a{transform:scale(2)}}@media screen{.a{fill:red}}</style>",
            r#"<style media="print">.a{transform:scale(2)}</style>"#,
            "<style>svg>.a{transform:scale(2)}.a{rotate:0deg;transform:;--x:9}</style>",
            r#"<style>.a:hover{fill:red}.a{content:";transform:scale(2)"}</style>"#,
            r#"<style>g{transform-origin:9px 9px}</style><g transform="translate(5)"/>"#,
        ] {
            assert_eq!(styled(style), [""; 0], "{style}");
        }
        let sized = |svg: &str| read(format!(r#"<svg {svg}><path d="M0 0H9"/></svg>"#).as_bytes()).unwrap().1.concat();
        let said = sized(r#"width="100mm" viewBox="0 0 100 100""#);
        assert!(said.contains("100.00 mm wide") && said.contains("at scale 3.779528"), "{said}");
        // Fitted inside, over the edges, or stretched.
        let both = r#"viewBox="0 0 96 48" width="2in" height="4in" preserveAspectRatio="#;
        assert!(sized(&format!(r#"{both}"xMidYMid meet""#)).contains("at scale 2 "));
        assert!(sized(&format!(r#"{both}"xMidYMid slice""#)).contains("at scale 8 "));
        assert!(sized(&format!(r#"{both}"none meet""#)).contains("Scale 2 "));
        let said = sized(&format!(r#"{both}"none""#));
        assert!(
            said.contains("50.80 mm wide and 101.60 mm high") && said.contains("Scale 2 ") && said.contains("scale 8 "),
            "{said}"
        );
        for fits in ["", r#"width="100mm""#, r#"width="96" viewBox="0 0 96 9""#, r#"width="1in" viewBox="0 0 96 9""#] {
            assert_eq!(sized(fits), "", "{fits}");
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let whole = r##"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY r "9"><!ENTITY s '&r;&#57;'>]>
<svg xmlns="x" xmlns:xlink='y'><!-- a --><style><![CDATA[ a < b ]]></style><g transform="rotate(30, 1 2)">
<path id="a" d="M0,0 C1 2 3 4 5 &#x36; z"/></g><circle r="&s;"/><use xlink:href="#a" x="1.5e1"/></svg>"##;
        let (sketch, _) = read(whole.as_bytes()).unwrap();
        assert_eq!(told(&sketch).last().unwrap(), "circle 0,0 26.194");
        for end in 0..whole.len() - 1 {
            assert_eq!(read(&whole.as_bytes()[..end]).unwrap_err().code, "FILE_ERROR", "{}", &whole[..end]);
        }
        for i in 0..whole.len() {
            for byte in [b'<', b'>', b'&', b'"', b'-', b'9', b'(', b' ', 0, 0xff] {
                let mut file = whole.as_bytes().to_vec();
                file[i] = byte;
                let _ = read(&file);
            }
        }
        let bomb: String =
            (1..30).map(|i| format!(r#"<!ENTITY a{i} "{}">"#, format!("&a{};", i - 1).repeat(9))).collect();
        let uses: String = (1..30)
            .map(|i| format!(r#"<g id="a{i}">{}</g>"#, format!(r##"<use xlink:href="#a{}"/>"##, i - 1).repeat(9)))
            .collect();
        for (file, code) in [
            ("<html/>".to_owned(), "FILE_ERROR"),
            (format!("<svg>{}", "<g>".repeat(100_000)), "FILE_ERROR"),
            (format!(r#"<!DOCTYPE svg [<!ENTITY a0 "a">{bomb}]><svg id="&a29;"/>"#), "FILE_ERROR"),
            (r#"<!DOCTYPE svg [<!ENTITY a "&a;">]><svg id="&a;"/>"#.to_owned(), "FILE_ERROR"),
            (format!(r##"<svg><defs><path id="a0" d="M0 0H9"/>{uses}</defs><use xlink:href="#a29"/></svg>"##), "LIMIT"),
            (format!(r#"<svg><path d="M0 0{}"/></svg>"#, "h1v1".repeat(100_000)), "LIMIT"),
            (
                format!(
                    r##"<svg><defs><path id="a" d="M0 0{}h0"/></defs>{}</svg>"##,
                    " ".repeat(1 << 20),
                    r##"<use xlink:href="#a"/>"##.repeat(4)
                ),
                "LIMIT",
            ),
            (
                format!(
                    "<svg><style>{}</style><path class='{}a' d='M0 0H9'/></svg>",
                    ".a.a.a{r:0}".repeat(9_000),
                    "b ".repeat(9_000)
                ),
                "LIMIT",
            ),
            (format!("<svg><style>{}a{{{}}}</style></svg>", "a,".repeat(50_000), "r:0;".repeat(25_000)), "LIMIT"),
            (
                format!(
                    "<svg><style>{}</style><g class='{}'>{}</g></svg>",
                    ".x .y{}".repeat(500),
                    "z ".repeat(200_000),
                    "<path class='y' d='M0 0H9'/>".repeat(100)
                ),
                "LIMIT",
            ),
            (
                format!(
                    r##"<svg><defs><g id="a">{}</g></defs>{}</svg>"##,
                    "<title/>".repeat(1_000),
                    r##"<use xlink:href="#a"/>"##.repeat(200)
                ),
                "LIMIT",
            ),
        ] {
            let e = read(file.as_bytes()).err().unwrap_or_else(|| panic!("{:.90} is drawn", file));
            assert_eq!(e.code, code, "{:.90}: {}", file, e.message);
        }
        let wide: Vec<u8> =
            "\u{feff}<svg><path d='M0 0H96'/></svg>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(told(&read(&wide).unwrap().0), ["line 0,0 25.4,0"]);
    }
}
