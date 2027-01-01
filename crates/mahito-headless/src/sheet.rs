//! Sheet metal: its rules, and the components that have one.

use mahito_model::Way;
use mahito_model::doc::{Circular, Component, Document, Mirror, PathPattern, ROOT, Rectangular, Repeated, What};
use mahito_model::sheet::{Length, Placement, ReliefShape, Rule, Sheet, ThreeBendShape, TwoBendShape};
use mahito_model::units::{Kind, Units};
use mahito_script::{Failure, Value};

use crate::{Args, Got, List, Obj, State, failure, needs_fusion};

mod flanges;
mod flat;
mod hems;
mod unfold;

pub(crate) use flanges::{Input, Of, is_list};

/// What there is to sheet metal besides the features themselves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Thing {
    /// The rules that Fusion brings along. Mahito knows one of them.
    Library,
    /// A rule by its id, and the one of the library by none.
    Rule(Option<String>),
    Length(Option<String>, Length),
    /// What a flange was made from.
    Definition(String),
    /// The edges a flange is on, one of them, and the radius it has of its own.
    Edges(Of),
    Edge(Of, usize),
    Radius(Of),
}

const RELIEFS: [ReliefShape; 3] = [ReliefShape::Straight, ReliefShape::Tear, ReliefShape::Round];
const TWO_BENDS: [TwoBendShape; 7] = [
    TwoBendShape::Round,
    TwoBendShape::Square,
    TwoBendShape::Tear,
    TwoBendShape::Trim,
    TwoBendShape::Linear,
    TwoBendShape::Arc,
    TwoBendShape::Laser,
];
const PLACEMENTS: [Placement; 4] = [Placement::None, Placement::Intersection, Placement::Tangent, Placement::Vertex];
const THREE_BENDS: [ThreeBendShape; 4] =
    [ThreeBendShape::None, ThreeBendShape::Intersection, ThreeBendShape::Full, ThreeBendShape::Radius];

const LIBRARY: [&str; 5] =
    ["Steel (in)", "Stainless Steel (mm)", "Stainless Steel (in)", "Aluminum (mm)", "Aluminum (in)"];

/// How a script gets round what the modeller cannot do.
pub(crate) fn way(way: Way) -> &'static str {
    match way {
        Way::TrimBends => {
            "Set `rule.twoBendReliefShape = adsk.fusion.TwoBendReliefShapes.TrimToBendTwoBendReliefShape`. In a \
             component of `occurrences.addNewSheetMetalComponent(transform)` the rule has that from the start."
        }
        Way::HeadToTail => "Draw them in turn: `lines.addByTwoPoints(last.endSketchPoint, next)`.",
        Way::InTurns => "Make a feature for the edges of each: together they can make the part.",
        Way::TangentHeight => {
            "Set `heightDatumType = adsk.fusion.FlangeHeightDatumTypes.TangentToBendFlangeHeightDatumType`, and \
             `bendPositionType` to StartEdge or TangentToSide of adsk.fusion.BendPositionTypes."
        }
        Way::HemPosition => "Use StartEdge or TangentToSide of adsk.fusion.BendPositionTypes.",
        Way::RefoldFirst => {
            "Refold it first: `refolds.add(refolds.createInput(unfold))`, with `component.features.refoldFeatures`."
        }
        Way::PlainSheet => {
            "Suppress what makes it for this file, or draw the outline in a sketch and export that `sketch`."
        }
        Way::OtherSheet => "Change its measures, or make the part in Fusion with `ma fusion run`.",
    }
}

/// The number an enumeration of the API has for a value.
fn number<T: PartialEq>(all: &[T], it: &T) -> Value {
    (all.iter().position(|other| other == it).unwrap_or(0) as f64).into()
}

/// The value an argument picks from an enumeration.
fn picked<T: Copy>(args: &Args, i: usize, all: &[T], name: &str) -> Got<T> {
    let at = args.index(i)?;
    all.get(at).copied().ok_or_else(|| args.wrong(i, &format!("one of adsk.fusion.{name}")))
}

/// The property of a rule that is one of its lengths.
fn length(prop: &str) -> Option<Length> {
    Some(match prop {
        "thickness" => Length::Thickness,
        "bendRadius" => Length::Radius,
        "gap" => Length::Gap,
        "reliefWidth" => Length::ReliefWidth,
        "reliefDepth" => Length::ReliefDepth,
        "reliefRemnant" => Length::Remnant,
        "twoBendReliefSize" => Length::TwoSize,
        "threeBendReliefRadius" => Length::ThreeRadius,
        _ => return None,
    })
}

fn is_metric(units: Units) -> bool {
    matches!(units, Units::Millimetres | Units::Centimetres | Units::Metres)
}

impl State {
    pub(crate) fn thing_class(&self, thing: &Thing) -> &'static str {
        match thing {
            Thing::Library => "fusion.SheetMetalRules",
            Thing::Rule(_) => "fusion.SheetMetalRule",
            Thing::Length(..) => "fusion.SheetMetalRuleValue",
            _ => self.sheet_class(thing),
        }
    }

    fn rule(&self, id: &Option<String>) -> Got<Rule> {
        let Some(id) = id else { return Ok(Rule::library()) };
        let gone = || Failure::new("LOST_REFERENCE", "The sheet metal rule is no longer in the design.");
        self.model.doc.rules.iter().find(|rule| rule.id == *id).cloned().ok_or_else(gone)
    }

    /// The rule that new sheet metal goes by, in a component made for it or in another.
    fn first_rule(&self, sheet: bool) -> Got<Rule> {
        if is_metric(self.model.doc.units) {
            return Ok(if sheet { Rule::library() } else { Rule::plain() });
        }
        Err(needs_fusion("Sheet metal in a design in inches")
            .hint("Start the design in millimetres: what rule Fusion begins with in inches is not known to Mahito."))
    }

    /// Without any rule, Fusion has the list of them as well, and all that it is asked fails.
    fn has_rules(&self) -> Got<()> {
        if self.model.doc.rules.is_empty() {
            return Err(Failure::new(
                "FUSION_ERROR",
                "The design has no sheet metal rules, because it has no sheet metal.",
            )
            .hint("`occurrences.addNewSheetMetalComponent(transform)` and a base flange each bring one."));
        }
        Ok(())
    }

    pub(crate) fn sheet_rules(&self) -> Got<Vec<Obj>> {
        self.has_rules()?;
        Ok(self.model.doc.rules.iter().map(|rule| Obj::Sheet(Thing::Rule(Some(rule.id.clone())))).collect())
    }

    pub(crate) fn sheet_name(&self, thing: &Thing) -> Option<String> {
        match thing {
            Thing::Rule(id) => self.rule(id).ok().map(|rule| rule.name),
            _ => None,
        }
    }

    /// Adds a component that sheet metal can be made in.
    pub(crate) fn new_component(&mut self, parent: &str, sheet: bool) -> Got<String> {
        let rule = if sheet { Some(self.first_rule(true)?) } else { None };
        let end = self.model.doc.timeline.len();
        self.change(end, |doc| {
            // In a document from `ma pull` the ids can be ahead of the numbers in the names.
            let (n, id) = loop {
                let n = doc.count("Component");
                let id = format!("c{n}");
                if doc.component(&id).is_none() {
                    break (n, id);
                }
            };
            let name = doc.free_component_name(&format!("Component{n}"), &id);
            let rule = rule.map(|rule| {
                use_a_number(doc, &rule);
                doc.add_rule(rule)
            });
            // What comes in it will be of the same as in the component it is made in.
            let material = doc.component(parent).and_then(|c| c.material.clone());
            doc.components.push(Component { id: id.clone(), name, material, rule });
            Ok(id)
        })
    }

    /// The component that new bodies go into, whichever a flange's collection is of.
    pub(crate) fn active(&self) -> String {
        let there = self.model.doc.component(&self.active).is_some();
        if there { self.active.clone() } else { ROOT.to_owned() }
    }

    /// The rules of the design, or its library, or the rule of a component.
    pub(crate) fn get_rules(&mut self, component: Option<&str>, prop: &str) -> Got<Value> {
        match (component, prop) {
            (Some(component), _) => {
                let rule = self.model.doc.rule(component).map(|rule| Obj::Sheet(Thing::Rule(Some(rule.id.clone()))));
                Ok(rule.map_or(Value::Null, |rule| self.put(rule)))
            }
            (None, "librarySheetMetalRules") => Ok(self.put(Obj::Sheet(Thing::Library))),
            (None, _) => Ok(self.put(Obj::List(List::Rules))),
        }
    }

    pub(crate) fn set_rule(&mut self, component: &str, args: &Args) -> Got<()> {
        let wanted = "a rule of design.designSheetMetalRules";
        let Obj::Sheet(Thing::Rule(Some(rule))) = self.obj(args, 0, wanted)? else {
            return Err(args.wrong(0, wanted).hint("`addByCopy(rule, name)` brings one from the library."));
        };
        let doc = &self.model.doc;
        let at = doc.rule(component).map_or(doc.timeline.len(), |was| doc.first_by_rule(&was.id));
        self.change(at, |doc| {
            doc.follow_rule(component, &rule);
            Ok(())
        })
    }

    /// Whether a body is sheet metal, as a copy of one is.
    pub(crate) fn is_sheet(&self, body: &str) -> Got<bool> {
        let unknown = || needs_fusion("Telling whether this copy of a body is sheet metal");
        self.known_sheet(body).ok_or_else(unknown)
    }

    fn known_sheet(&self, body: &str) -> Option<bool> {
        let doc = &self.model.doc;
        let sheet = |feature: &str| matches!(doc.feature(feature).map(|f| &f.what), Some(What::Sheet(_)));
        let maker = body.split(':').next().unwrap_or_default();
        if sheet(maker) || doc.rules.is_empty() {
            return Some(sheet(maker));
        }
        match doc.feature(maker).map(|f| &f.what) {
            Some(
                What::Mirror(Mirror { what, .. })
                | What::Rectangular(Rectangular { what, .. })
                | What::Circular(Circular { what, .. })
                | What::Along(PathPattern { what, .. }),
            ) => match what {
                Repeated::Bodies(of) => {
                    let first = self.known_sheet(of.first()?)?;
                    of.iter().all(|one| self.known_sheet(one) == Some(first)).then_some(first)
                }
                Repeated::Features(of) => (!of.iter().any(|id| sheet(id))).then_some(false),
                // It makes no bodies.
                Repeated::Occurrences(_) => Some(false),
            },
            // A piece is what it was cut from.
            _ => doc.cut_from(body).map_or(Some(false), |whole| self.known_sheet(whole)),
        }
    }

    pub(crate) fn get_sheet(&mut self, thing: &Thing, prop: &str) -> Got<Option<Value>> {
        match thing {
            Thing::Library => {
                let what = "The list of the sheet metal rules in the library";
                Err(needs_fusion(what).hint("Mahito has one of them: `itemByName('Steel (mm)')`."))
            }
            Thing::Rule(id) => {
                let rule = self.rule(id)?;
                Ok(Some(match prop {
                    "name" => rule.name.into(),
                    "kFactor" => rule.k.into(),
                    "units" => "mm".into(),
                    "parentDesign" => self.put(Obj::Design),
                    "isUsed" => self.model.doc.components.iter().any(|c| c.rule.is_some() && c.rule == *id).into(),
                    "reliefShape" => number(&RELIEFS, &rule.relief.shape),
                    "twoBendReliefShape" => number(&TWO_BENDS, &rule.two.shape),
                    "twoBendReliefPlacement" => number(&PLACEMENTS, &rule.two.placement),
                    "threeBendReliefShape" => number(&THREE_BENDS, &rule.three.shape),
                    _ => match length(prop) {
                        Some(of) => self.put(Obj::Sheet(Thing::Length(id.clone(), of))),
                        None => return Ok(None),
                    },
                }))
            }
            Thing::Length(id, of) => {
                let rule = self.rule(id)?;
                Ok(Some(match prop {
                    "expression" => rule.text(*of).clone().into(),
                    "value" => rule.worked_out(*of, &self.model).map_err(failure)?.into(),
                    _ => return Ok(None),
                }))
            }
            _ => self.get_part(thing, prop),
        }
    }

    pub(crate) fn set_sheet(&mut self, thing: &Thing, prop: &str, args: &Args) -> Got<bool> {
        let (Thing::Rule(id) | Thing::Length(id, _)) = thing else { return self.set_part(thing, prop, args) };
        let Some(id) = id else {
            return Err(Failure::new(
                "MODEL_ERROR",
                "The rules of the library are for every design, and stay as they are.",
            )
            .hint("Copy it into this one: `design.designSheetMetalRules.addByCopy(rule, name)`."));
        };
        let mut rule = self.rule(&Some(id.clone()))?;
        match (thing, prop) {
            (Thing::Rule(_), "name") => match args.text(0)? {
                "" => return Err(args.wrong(0, "a name")),
                name => name.clone_into(&mut rule.name),
            },
            (Thing::Rule(_), "kFactor") => {
                rule.k = args.num(0)?;
                if !(0.0..=1.0).contains(&rule.k) {
                    return Err(args.wrong(0, "between 0 and 1"));
                }
            }
            (Thing::Rule(_), "reliefShape") => rule.relief.shape = picked(args, 0, &RELIEFS, "BendReliefShapes")?,
            (Thing::Rule(_), "twoBendReliefShape") => {
                rule.two.shape = picked(args, 0, &TWO_BENDS, "TwoBendReliefShapes")?;
            }
            (Thing::Rule(_), "twoBendReliefPlacement") => {
                rule.two.placement = picked(args, 0, &PLACEMENTS, "TwoBendReliefPlacements")?;
            }
            (Thing::Rule(_), "threeBendReliefShape") => {
                rule.three.shape = picked(args, 0, &THREE_BENDS, "ThreeBendReliefShapes")?;
            }
            (Thing::Length(_, of), "expression") => args.text(0)?.trim().clone_into(rule.text_mut(*of)),
            (Thing::Length(_, of), "value") => {
                *rule.text_mut(*of) = Units::Centimetres.show(args.num(0)?, Kind::Length)
            }
            _ => return Ok(false),
        }
        let at = self.model.doc.first_by_rule(id);
        self.change(at, |doc| {
            if let Some(it) = doc.rule_mut(id) {
                *it = rule;
            }
            Ok(())
        })?;
        Ok(true)
    }

    pub(crate) fn call_sheet(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        match (obj, name) {
            (Obj::Sheet(Thing::Library), "itemByName") => match args.text(0)? {
                "Steel (mm)" => Ok(Some(self.put(Obj::Sheet(Thing::Rule(None))))),
                other if LIBRARY.contains(&other) => Err(needs_fusion(&format!("The sheet metal rule '{other}'"))
                    .hint("Mahito has 'Steel (mm)'. Copy that one, and set its thickness, bend radius and K factor.")),
                _ => Ok(Some(Value::Null)),
            },
            (Obj::Sheet(Thing::Library), "item") => self.get_sheet(&Thing::Library, "count"),
            (Obj::Sheet(Thing::Library), "addByCopy") => {
                Err(Failure::new("MODEL_ERROR", "The rules of the library are for every design.")
                    .hint("Add it to this one: `design.designSheetMetalRules.addByCopy(rule, name)`."))
            }
            (Obj::List(List::Rules), "addByCopy") => {
                self.has_rules()?;
                let wanted = "a SheetMetalRule";
                let Obj::Sheet(Thing::Rule(from)) = self.obj(args, 0, wanted)? else {
                    return Err(args.wrong(0, wanted));
                };
                let (from, name) = (self.rule(&from)?, args.text(1)?.to_owned());
                if name.is_empty() {
                    return Err(args.wrong(1, "a name"));
                }
                let end = self.model.doc.timeline.len();
                let id = self.change(end, |doc| Ok(doc.add_rule(Rule { name, ..from })))?;
                Ok(Some(self.put(Obj::Sheet(Thing::Rule(Some(id))))))
            }
            (Obj::List(list @ List::Features(c, of)), _) if unfold::is_list(list) => {
                let refold = *of == Some("fusion.RefoldFeatures");
                match name {
                    "add" => self.add_fold(c, refold, args).map(Some),
                    "createInput" => {
                        let sheet = self.begin_fold(c, refold, args)?;
                        Ok(Some(self.new_input(c, Some(sheet))))
                    }
                    _ => Ok(None),
                }
            }
            (Obj::List(List::Features(c, of)), "add") => {
                self.add_flange(c, *of == Some("fusion.HemFeatures"), args).map(Some)
            }
            (Obj::List(List::Features(c, _)), _) => self.begin(c, name, args),
            (Obj::Sheet(Thing::Rule(id)), "deleteMe") => {
                let rule = self.rule(id)?;
                let Some(id) = id else {
                    return Err(Failure::new("MODEL_ERROR", "The rules of the library are for every design."));
                };
                if self.model.doc.components.iter().any(|c| c.rule.as_ref() == Some(id)) {
                    return Err(Failure::new("FUSION_ERROR", format!("A component goes by the rule '{}'.", rule.name))
                        .hint("Fusion deletes only rules that no component uses: `rule.isUsed`."));
                }
                let end = self.model.doc.timeline.len();
                self.change(end, |doc| {
                    doc.rules.retain(|rule| rule.id != *id);
                    Ok(())
                })?;
                Ok(Some(true.into()))
            }
            (Obj::Sheet(thing), _) => self.call_part(thing, name, args),
            _ => Ok(None),
        }
    }

    /// Adds a feature of sheet metal, in a component that gets a rule with it if it has none.
    fn add_sheet(&mut self, component: &str, sheet: Sheet) -> Got<String> {
        let before = self.model.clone();
        let added = self.ruled(component).and_then(|()| self.add_feature(component, What::Sheet(sheet)));
        if added.is_err() {
            self.model = before;
        }
        added
    }

    /// Sees to it that a component has a sheet metal rule.
    fn ruled(&mut self, component: &str) -> Got<()> {
        if self.model.doc.rule(component).is_some() {
            return Ok(());
        }
        let (rule, end) = (self.first_rule(false)?, self.model.doc.timeline.len());
        self.change(end, |doc| {
            use_a_number(doc, &rule);
            let id = doc.add_rule(rule);
            doc.follow_rule(component, &id);
            Ok(())
        })
    }

    /// A new body goes into the active component in Fusion, whichever the collection is of.
    fn is_active(&self, component: &str) -> Got<()> {
        let active = self.active();
        if active == component {
            return Ok(());
        }
        let name = |id: &str| self.name_of(&Obj::Component(id.to_owned())).unwrap_or_default();
        let (active, wanted) = (name(&active), name(component));
        let message = format!("Fusion puts a new flange in the active component, {active}, and not in {wanted}.");
        Err(Failure::new("MODEL_ERROR", message)
            .hint("Activate it first: `occurrence.activate()`, or `design.activateRootComponent()`."))
    }
}

/// The first rule of its name in a design uses up a number of dimensions in Fusion.
fn use_a_number(doc: &mut Document, rule: &Rule) {
    if doc.rules.iter().all(|other| other.name != rule.name) {
        doc.count("d");
    }
}

#[cfg(test)]
mod tests;
