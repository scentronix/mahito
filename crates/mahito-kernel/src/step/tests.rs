//! Files as other programs write them, each with its own order, seams and units. All of them were
//! written for these tests.

use std::f64::consts::{PI, TAU};

use super::*;
use crate::brep::Brep;
use crate::build::Registry;

/// Millimetres and radians.
const MM: &str = "#901=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));
#902=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));
#903=(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT());
#900=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903))REPRESENTATION_CONTEXT('',''));
";

/// Inches and degrees, each told by what it is in the metric one.
const INCH: &str = "#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT ( 3 ) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT ( ( #907 ) )
  GLOBAL_UNIT_ASSIGNED_CONTEXT ( ( #904, #905, #903 ) ) REPRESENTATION_CONTEXT ( 'NONE', 'WORKSPACE' ) ) ;
#907 = UNCERTAINTY_MEASURE_WITH_UNIT ( LENGTH_MEASURE( 1.0E-05 ), #904, 'distance_accuracy_value', 'NONE');
#904 = ( CONVERSION_BASED_UNIT ( 'INCH', #908 ) LENGTH_UNIT ( ) NAMED_UNIT ( #909 ) ) ;
#908 = LENGTH_MEASURE_WITH_UNIT ( LENGTH_MEASURE( 25.4 ), #901 ) ;
#905 = ( CONVERSION_BASED_UNIT ( 'DEGREE', #906 ) NAMED_UNIT ( #909 ) PLANE_ANGLE_UNIT ( ) ) ;
#906 = PLANE_ANGLE_MEASURE_WITH_UNIT ( PLANE_ANGLE_MEASURE( 0.01745329251994329 ), #902 ) ;
#909 = DIMENSIONAL_EXPONENTS ( 1., 0., 0., 0., 0., 0., 0. ) ;
#901 = ( LENGTH_UNIT ( ) NAMED_UNIT ( * ) SI_UNIT ( .MILLI., .METRE. ) ) ;
#902 = ( NAMED_UNIT ( * ) PLANE_ANGLE_UNIT ( ) SI_UNIT ( $, .RADIAN. ) ) ;
#903 = ( NAMED_UNIT ( * ) SI_UNIT ( $, .STERADIAN. ) SOLID_ANGLE_UNIT ( ) ) ;
";

fn file(data: &[&str]) -> Vec<u8> {
    let data = data.concat();
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('rod.step','2024-05-01T10:00:00',('Nobody'),('Example Works'),'CAD 1.0','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{data}ENDSEC;\nEND-ISO-10303-21;\n"
    )
    .into_bytes()
}

fn made(bytes: &[u8]) -> Vec<(String, Brep)> {
    let import = read(bytes).unwrap();
    let mut registry = Registry::default();
    let solid = |p: &Part| {
        let plan = p.outline.plan(&mut registry).unwrap();
        (p.name.clone(), plan.solid(|i| format!("face:{i}").into()).unwrap().1)
    };
    import.bodies.iter().map(solid).collect()
}

#[track_caller]
fn is(b: &Brep, counts: (usize, usize), volume: f64, area: f64) {
    assert_eq!((b.faces.len(), b.edges.len()), counts);
    assert!((b.volume - volume).abs() < 1e-9 * volume, "{} is not {volume}", b.volume);
    assert!((b.area - area).abs() < 1e-9 * area, "{} is not {area}", b.area);
}

/// The points, axes and circles of a rod of 5 by 10 about Z, for the ones below.
const ROD: &str = "#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=CARTESIAN_POINT('',(0.,0.,10.));
#3=DIRECTION('',(0.,0.,1.));
#4=DIRECTION('',(1.,0.,0.));
#5=AXIS2_PLACEMENT_3D('',#1,#3,#4);
#6=AXIS2_PLACEMENT_3D('',#2,#3,#4);
#7=CIRCLE('',#5,5.);
#8=CIRCLE('',#6,5.);
#9=CARTESIAN_POINT('',(5.,0.,0.));
#10=CARTESIAN_POINT('',(5.,0.,10.));
#11=VERTEX_POINT('',#9);
#12=VERTEX_POINT('',#10);
#13=EDGE_CURVE('',#11,#11,#7,.T.);
#14=EDGE_CURVE('',#12,#12,#8,.T.);
#15=PLANE('',#5);
#16=PLANE('',#6);
#17=CYLINDRICAL_SURFACE('',#5,5.);
";

/// With a seam up its side.
const SEAMED: &str = "#20=VECTOR('',#3,1.);
#21=LINE('',#9,#20);
#22=EDGE_CURVE('',#11,#12,#21,.T.);
#23=ORIENTED_EDGE('',*,*,#13,.F.);
#24=ORIENTED_EDGE('',*,*,#14,.T.);
#25=EDGE_LOOP('',(#23));
#26=EDGE_LOOP('',(#24));
#27=ORIENTED_EDGE('',*,*,#13,.T.);
#28=ORIENTED_EDGE('',*,*,#22,.T.);
#29=ORIENTED_EDGE('',*,*,#14,.F.);
#30=ORIENTED_EDGE('',*,*,#22,.F.);
#31=EDGE_LOOP('',(#27,#28,#29,#30));
#32=FACE_BOUND('',#25,.T.);
#33=FACE_BOUND('',#26,.T.);
#34=FACE_BOUND('',#31,.T.);
#35=ADVANCED_FACE('',(#32),#15,.F.);
#36=ADVANCED_FACE('',(#33),#16,.T.);
#37=ADVANCED_FACE('',(#34),#17,.T.);
#38=CLOSED_SHELL('',(#35,#36,#37));
#39=MANIFOLD_SOLID_BREP('Rod',#38);
";

/// A shape of its own, with a product.
const SHAPE: &str = "#40=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#5,#39),#900);
";

#[test]
fn a_seam_is_no_edge() {
    let all = made(&file(&[ROD, SEAMED, SHAPE, MM]));
    assert_eq!(all[0].0, "Rod");
    is(&all[0].1, (3, 2), PI * 0.25, PI * 1.5);
}

/// Another program: the last record first, no seam, loops walked the other way, inches, and everything
/// spread over lines and comments.
#[test]
fn records_in_any_order_and_without_seams() {
    let bare = "#39 = MANIFOLD_SOLID_BREP ( 'N\\X2\\00E9\\X0\\ ''1''' , #38 ) ;
#38 = CLOSED_SHELL ( 'NONE', ( #37 , #35,
   #36 ) ) ;
#37 = ADVANCED_FACE ( 'NONE', ( #32, #33 ), #17, .T. ) ; /* two edges; no seam */
#36 = ADVANCED_FACE ( 'NONE', ( #42 ), #16, .T. ) ;
#35 = ADVANCED_FACE ( 'NONE', ( #41 ), #15, .F. ) ;
#33 = FACE_BOUND ( 'NONE', #26, .F. ) ;
#32 = FACE_OUTER_BOUND ( 'NONE', #25, .T. ) ;
#41 = FACE_OUTER_BOUND ( 'NONE', #25, .F. ) ;
#42 = FACE_OUTER_BOUND ( 'NONE', #26, .T. ) ;
#26 = EDGE_LOOP ( 'NONE', ( #24 ) ) ;
#25 = EDGE_LOOP ( 'NONE', ( #23 ) ) ;
#24 = ORIENTED_EDGE ( 'NONE', *, *, #14, .T. ) ;
#23 = ORIENTED_EDGE ( 'NONE', *, *, #13, .T. ) ;
";
    let rod: String = ROD.lines().rev().map(|l| format!("{}\n", l.replace('(', " (\n ").replace(',', " , "))).collect();
    let all = made(&file(&[INCH, SHAPE, bare, &rod]));
    assert_eq!(all[0].0, "Né '1'");
    is(&all[0].1, (3, 2), PI * 250.0 * 2.54f64.powi(3), PI * 150.0 * 2.54 * 2.54);
}

/// The digits a program writes and what it takes for equal are little. Anything more is another shape.
#[test]
fn faces_and_edges_that_contradict_each_other_are_refused() {
    let plan = |rod: &str| {
        let import = read(&file(&[rod, SEAMED, SHAPE, MM])).unwrap();
        import.bodies[0].outline.plan(&mut Registry::default()).map(|_| ()).map_err(|e| e.to_string())
    };
    for (by, fits) in [("5.009", true), ("5.011", false), ("5.09", false)] {
        let wider = plan(&ROD.replace("SURFACE('',#5,5.)", &format!("SURFACE('',#5,{by})")));
        assert_eq!(wider.is_ok(), fits, "{by}: {wider:?}");
    }
    for (by, says) in
        [("5.09", "by 0.090 mm, and 0.010 mm is the most"), ("5.01002", "by 0.01002 mm, and 0.01000 mm is the most")]
    {
        let error = plan(&ROD.replace("SURFACE('',#5,5.)", &format!("SURFACE('',#5,{by})"))).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    let higher = ROD.replace(
        "#16=PLANE('',#6)",
        "#16=PLANE('',#18);\n#18=AXIS2_PLACEMENT_3D('',#19,#3,#4);\n#19=CARTESIAN_POINT('',(0.,0.,10.02))",
    );
    assert!(plan(&higher).unwrap_err().contains("by 0.020 mm"));
}

/// Nothing between two semicolons is a statement too, and says nothing.
#[test]
fn an_empty_statement_is_passed_over() {
    let whole = String::from_utf8(file(&[ROD, SEAMED, SHAPE, MM])).unwrap();
    assert_eq!(made(whole.replace(";\n", ";;\n; /* ; */ ;").as_bytes()).len(), 1);
}

/// Programs that have no faces that go all the way round write two halves, and a flat face that is cut
/// in two stays that way.
#[test]
fn halves_of_a_round_face_are_one_face() {
    let halves = "#50=CARTESIAN_POINT('',(-5.,0.,0.));
#51=CARTESIAN_POINT('',(-5.,0.,10.));
#52=VERTEX_POINT('',#50);
#53=VERTEX_POINT('',#51);
#54=VECTOR('',#3,1.);
#55=LINE('',#9,#54);
#56=LINE('',#50,#54);
#60=EDGE_CURVE('',#11,#52,#7,.T.);
#61=EDGE_CURVE('',#52,#11,#7,.T.);
#62=EDGE_CURVE('',#12,#53,#8,.T.);
#63=EDGE_CURVE('',#53,#12,#8,.T.);
#64=EDGE_CURVE('',#11,#12,#55,.T.);
#65=EDGE_CURVE('',#52,#53,#56,.T.);
#66=VECTOR('',#4,1.);
#67=LINE('',#50,#66);
#68=EDGE_CURVE('',#52,#11,#67,.T.);
#70=ORIENTED_EDGE('',*,*,#60,.T.);
#71=ORIENTED_EDGE('',*,*,#65,.T.);
#72=ORIENTED_EDGE('',*,*,#62,.F.);
#73=ORIENTED_EDGE('',*,*,#64,.F.);
#74=ORIENTED_EDGE('',*,*,#61,.T.);
#75=ORIENTED_EDGE('',*,*,#64,.T.);
#76=ORIENTED_EDGE('',*,*,#63,.F.);
#77=ORIENTED_EDGE('',*,*,#65,.F.);
#78=ORIENTED_EDGE('',*,*,#62,.T.);
#79=ORIENTED_EDGE('',*,*,#63,.T.);
#80=ORIENTED_EDGE('',*,*,#60,.F.);
#81=ORIENTED_EDGE('',*,*,#61,.F.);
#82=ORIENTED_EDGE('',*,*,#68,.F.);
#83=ORIENTED_EDGE('',*,*,#68,.T.);
#90=EDGE_LOOP('',(#70,#71,#72,#73));
#91=EDGE_LOOP('',(#74,#75,#76,#77));
#92=EDGE_LOOP('',(#78,#79));
#93=EDGE_LOOP('',(#80,#82));
#94=EDGE_LOOP('',(#83,#81));
#100=FACE_OUTER_BOUND('',#90,.T.);
#101=FACE_OUTER_BOUND('',#91,.T.);
#102=FACE_OUTER_BOUND('',#92,.T.);
#103=FACE_OUTER_BOUND('',#93,.T.);
#104=FACE_OUTER_BOUND('',#94,.T.);
#110=ADVANCED_FACE('',(#100),#17,.T.);
#111=ADVANCED_FACE('',(#101),#17,.T.);
#112=ADVANCED_FACE('',(#102),#16,.T.);
#113=ADVANCED_FACE('',(#103),#15,.F.);
#114=ADVANCED_FACE('',(#104),#15,.F.);
#38=CLOSED_SHELL('',(#110,#111,#112,#113,#114));
#39=MANIFOLD_SOLID_BREP('',#38);
";
    let all = made(&file(&[ROD, halves, SHAPE, MM]));
    let (faces, edges) = (all[0].1.faces.len(), all[0].1.edges.len());
    assert!((all[0].1.volume - PI * 0.25).abs() < 1e-9, "{faces} faces, {edges} edges");
    assert_eq!(faces, 4);
}

/// A pointed cone with a hollow ball in it, one with a point for an edge and one without any.
#[test]
fn points_and_whole_surfaces() {
    let cone = "#1=CARTESIAN_POINT('',(0.,0.,0.));
#3=DIRECTION('',(0.,0.,-1.));
#4=DIRECTION('',(1.,0.,0.));
#5=AXIS2_PLACEMENT_3D('',#1,#3,#4);
#6=CONICAL_SURFACE('',#5,20.,45.);
#7=CIRCLE('',#5,20.);
#8=CARTESIAN_POINT('',(20.,0.,0.));
#9=VERTEX_POINT('',#8);
#10=EDGE_CURVE('',#9,#9,#7,.T.);
#11=CARTESIAN_POINT('',(0.,0.,20.));
#12=VERTEX_POINT('',#11);
#13=VERTEX_LOOP('',#12);
#14=FACE_BOUND('',#13,.T.);
#15=ORIENTED_EDGE('',*,*,#10,.F.);
#16=ORIENTED_EDGE('',*,*,#10,.T.);
#17=EDGE_LOOP('',(#15));
#18=EDGE_LOOP('',(#16));
#19=FACE_OUTER_BOUND('',#17,.T.);
#20=FACE_OUTER_BOUND('',#18,.T.);
#21=PLANE('',#5);
#22=ADVANCED_FACE('',(#19,#14),#6,.T.);
#23=ADVANCED_FACE('',(#20),#21,.T.);
#24=CLOSED_SHELL('',(#22,#23));
#30=CARTESIAN_POINT('',(0.,0.,5.));
#31=AXIS2_PLACEMENT_3D('',#30,$,$);
#32=SPHERICAL_SURFACE('',#31,3.);
#33=CARTESIAN_POINT('',(0.,0.,2.));
#34=VERTEX_POINT('',#33);
#35=VERTEX_LOOP('',#34);
#36=FACE_BOUND('',#35,.T.);
#37=ADVANCED_FACE('',(#36),#32,.T.);
#38=CLOSED_SHELL('',(#37));
#41=ORIENTED_CLOSED_SHELL('',*,#38,.F.);
#39=BREP_WITH_VOIDS('',#24,(#41));
";
    let all = made(&file(&[cone, SHAPE, INCH]));
    let (inch, r2) = (2.54f64, 2.0f64.sqrt());
    let volume = (PI * 8000.0 / 3.0 - 4.0 / 3.0 * PI * 27.0) * inch.powi(3);
    let area = (PI * 400.0 * (1.0 + r2) + 4.0 * PI * 9.0) * inch * inch;
    // Whether the ball is written inwards or not, it is a hollow.
    is(&all[0].1, (3, all[0].1.edges.len()), volume, area);
}

/// What makes a product of a shape: `n` is where its numbers begin.
fn product(n: usize, name: &str, shape: usize) -> String {
    format!(
        "#{}=PRODUCT('{name}','{name}','',());\n#{}=PRODUCT_DEFINITION_FORMATION('','',#{n});\n\
         #{}=PRODUCT_DEFINITION('design','',#{},$);\n#{}=PRODUCT_DEFINITION_SHAPE('','',#{});\n\
         #{}=SHAPE_DEFINITION_REPRESENTATION(#{},#{shape});\n",
        n,
        n + 1,
        n + 2,
        n + 1,
        n + 3,
        n + 2,
        n + 4,
        n + 3,
    )
}

/// One rod placed twice: beside where it is, and lying down.
const PLACES: &str = "#200=CARTESIAN_POINT('',(30.,0.,0.));
#201=AXIS2_PLACEMENT_3D('',#200,#3,#4);
#202=CARTESIAN_POINT('',(0.,40.,0.));
#203=AXIS2_PLACEMENT_3D('',#202,#4,#3);
#204=SHAPE_REPRESENTATION('',(#5,#201,#203),#900);
";

#[track_caller]
fn stand(all: &[(String, Brep)]) {
    assert_eq!(all.len(), 2);
    let mut centres: Vec<V3> = all.iter().map(|(_, b)| b.centre).collect();
    centres.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert!(centres[0].dist(v3(3.0, 0.0, 0.5)) < 1e-9, "{centres:?}");
    assert!(centres[1].dist(v3(0.5, 4.0, 0.0)) < 1e-9, "{centres:?}");
}

/// The use of a part in the assembly 222, by its definition and its shape, at one of the placements.
fn used(n: usize, (part, shape): (usize, usize), to: usize, swapped: bool) -> String {
    let (a, b, from, onto) = if swapped { (204, shape, to, 5) } else { (shape, 204, 5, to) };
    format!(
        "#{}=NEXT_ASSEMBLY_USAGE_OCCURRENCE('{n}','','',#222,#{part},$);\n\
         #{}=PRODUCT_DEFINITION_SHAPE('','',#{});\n\
         #{}=ITEM_DEFINED_TRANSFORMATION('','',#{from},#{onto});\n\
         #{}=(REPRESENTATION_RELATIONSHIP('','',#{a},#{b})\
         REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{})SHAPE_REPRESENTATION_RELATIONSHIP());\n\
         #{}=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{},#{});\n",
        n,
        n + 1,
        n,
        n + 2,
        n + 3,
        n + 2,
        n + 4,
        n + 3,
        n + 1,
    )
}

#[test]
fn an_assembly_places_its_parts() {
    let nameless = SEAMED.replace("'Rod'", "''");
    let parts = [product(210, "Pin", 40), product(220, "Both", 204)].concat();
    // Some programs have the two the wrong way round. Which is the assembly is told apart from that.
    for swapped in [false, true] {
        let placed = [used(230, (212, 40), 201, swapped), used(240, (212, 40), 203, swapped)].concat();
        let all = made(&file(&[ROD, &nameless, SHAPE, MM, PLACES, &parts, &placed]));
        stand(&all);
        assert!(all.iter().all(|(name, _)| name == "Pin"));
    }
}

/// Without a transformation a part is where its own shape has it.
#[test]
fn a_part_can_be_placed_by_nothing_but_its_shape() {
    let cap = "#44=MANIFOLD_SOLID_BREP('',#38);\n#45=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#5,#44),#900);\n";
    let parts = [product(210, "Pin", 40), product(220, "Both", 204), product(250, "Cap", 45), cap.into()].concat();
    let nameless = SEAMED.replace("'Rod'", "''");
    let pin = used(230, (212, 40), 201, false);
    let with = |more: &[&str]| {
        let import = read(&file(&[&[ROD, &nameless, SHAPE, MM, PLACES], more].concat())).unwrap();
        let made = import.bodies.iter().map(|part| {
            let brep = part.outline.plan(&mut Registry::default()).unwrap().solid(|f| format!("{f}").into()).unwrap().1;
            (part.name.clone(), (brep.centre * 10.0).array().map(f64::round))
        });
        (made.collect::<Vec<_>>(), import.left_out)
    };
    let of = |all: &[(&str, [f64; 3])]| all.iter().map(|(name, at)| ((*name).to_owned(), *at)).collect::<Vec<_>>();
    let there = |n: usize, [a, b]: [usize; 2]| {
        let use_ = used(n, (252, 45), 201, false);
        let lines: Vec<&str> = use_.lines().filter(|l| !l.contains("TRANSFORMATION")).collect();
        format!("{}\n#{}=SHAPE_REPRESENTATION_RELATIONSHIP('','',#{a},#{b});\n", lines.join("\n"), n + 3)
    };
    let (pin_at, cap_at) = (("Pin", [30.0, 0.0, 5.0]), ("Cap", [0.0, 0.0, 5.0]));
    for order in [[45, 204], [204, 45]] {
        let (made, left_out) = with(&[&parts, &pin, &there(240, order)]);
        assert_eq!((made, left_out.len()), (of(&[cap_at, pin_at]), 0), "{order:?}");
    }
    // The same part once more, somewhere else.
    let (made, left_out) = with(&[&parts, &there(230, [45, 204]), &used(240, (252, 45), 201, false)]);
    let all = [("Pin", cap_at.1), cap_at, ("Cap", pin_at.1)]; // the pin is in no assembly now
    assert_eq!((made, left_out.len()), (of(&all), 0));

    // An assembly that has the shape of its part. Of a second one nothing says where it is.
    let parts = [product(210, "Pin", 40), product(220, "Both", 40)].concat();
    let one = "#230=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#222,#212,$);\n";
    let (made, left_out) = with(&[&parts, one]);
    assert_eq!((made.len(), made[0].1, left_out.len()), (1, cap_at.1, 0));
    let (made, left_out) = with(&[&parts, one, &one.replace("#230", "#231")]);
    assert_eq!((made.len(), left_out), (1, vec!["Pin: no place in its assembly".to_owned()]));
}

/// What is no solid is told, also of a kind that no list here has. What is only drawn with it is not.
#[test]
fn every_item_that_is_left_out_is_named() {
    let surfaces = "surfaces without a volume";
    let recipe = "solids told by how they are made, not by their faces";
    for (item, told) in [
        ("SOLID_REPLICA('',#39,#5)", recipe),
        ("HALF_SPACE_SOLID('',#15,.T.)", recipe),
        ("ELLIPSOID('',#5,1.,2.,3.)", recipe),
        ("RECTANGULAR_PYRAMID('',#5,1.,1.,1.)", recipe),
        ("TRIANGULATED_SURFACE_SET('',$,3,((0.,0.,1.)),(1,2,3),((1,2,3)))", "meshes"),
        ("COMPLEX_TRIANGULATED_SURFACE_SET('',$,3,((0.,0.,1.)),(1,2,3),((1,2,3)),())", "meshes"),
        ("OPEN_SHELL('',(#35))", surfaces),
        ("ADVANCED_FACE('',(#32),#15,.T.)", surfaces),
        ("CYLINDRICAL_VOLUME('',#5,1.)", "cylindrical volume"),
        ("(GEOMETRIC_REPRESENTATION_ITEM()LATTICE(#38)REPRESENTATION_ITEM(''))", "lattice"),
        ("CIRCLE('',#5,3.)", ""),
        ("(BOUNDED_CURVE()B_SPLINE_CURVE(1,(#1,#2),.UNSPECIFIED.,.F.,.F.)CURVE())", ""),
        ("POINT_SET('',(#1))", ""),
    ] {
        let shape = SHAPE.replace("(#5,#39)", "(#5,#39,#300)");
        assert_ne!(shape, SHAPE);
        let import = read(&file(&[ROD, SEAMED, &shape, MM, &product(210, "Pin", 40), &format!("#300={item};\n")]));
        let wanted: Vec<String> = [told].iter().filter(|t| !t.is_empty()).map(|t| format!("Pin: {t}")).collect();
        assert_eq!(import.unwrap().left_out, wanted, "{item}");
    }
}

/// A shape with a thousand places in it is not read again for each of them.
#[test]
fn a_flat_assembly_of_many_parts_is_read() {
    let parts = [product(210, "Pin", 40), product(220, "Both", 204)].concat();
    let (mut places, mut uses) = (String::new(), String::new());
    let n = 5000;
    for i in 0..n {
        places += &format!(",#{}", 1001 + 10 * i);
        uses += &format!(
            "#{}=CARTESIAN_POINT('',({}.,0.,0.));\n#{}=AXIS2_PLACEMENT_3D('',#{},#3,#4);\n{}",
            1000 + 10 * i,
            12 * i,
            1001 + 10 * i,
            1000 + 10 * i,
            used(1002 + 10 * i, (212, 40), 1001 + 10 * i, false),
        );
    }
    let all = PLACES.replace("(#5,#201,#203)", &format!("(#5,#201,#203{places})"));
    let import = read(&file(&[ROD, SEAMED, SHAPE, MM, &all, &parts, &uses])).unwrap();
    assert_eq!((import.bodies.len(), import.left_out.len()), (n, 0));
}

/// What an assembly names and does not come with is told, by its name and why.
#[test]
fn what_is_missing_is_named() {
    let empty = "#50=SHAPE_REPRESENTATION('',(#5),#900);\n";
    let sheets = "#51=SHAPE_REPRESENTATION('',(#5,#52,#53),#900);
#52=SHELL_BASED_SURFACE_MODEL('',());
#53=BLOCK('',#5,1.,1.,1.);
";
    let parts =
        [product(210, "Pin", 40), product(220, "Both", 204), product(250, "Cap", 50), product(260, "Lid", 51)].concat();
    let pin = used(230, (212, 40), 201, false);
    let with = |more: &[&str]| read(&file(&[&[ROD, SEAMED, SHAPE, MM, PLACES, empty, sheets, &parts], more].concat()));
    let told = |more: &[&str]| {
        let import = with(more).unwrap();
        assert_eq!((import.bodies.len(), import.product.name.as_str()), (1, "Both"));
        import.left_out
    };
    let lid = ["Lid: solids told by how they are made, not by their faces", "Lid: surfaces without a volume"];

    // Parts whose shape is in a file of its own: with a shape that has nothing in it, and without any.
    let others = [used(270, (252, 50), 203, false), used(280, (262, 51), 203, false)].concat();
    assert_eq!(told(&[&pin, &others]), [&["Cap: no shape in the file"][..], &lid].concat());
    let nothing = "#290=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#222,#302,$);\n";
    let cover =
        product(300, "Cover", 50).replace("SHAPE_DEFINITION_REPRESENTATION", "PROPERTY_DEFINITION_REPRESENTATION");
    let twice = format!("{nothing}{}", nothing.replace("#290", "#291"));
    assert!(told(&[&pin, &others, &cover, &twice]).contains(&"Cover: no shape in the file (2 times)".to_owned()));

    // The same pin again, which nothing says the place of. With no other there is nothing to import.
    let again = "#290=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#222,#212,$);\n";
    let left = told(&[&pin, &others, again]);
    assert!(left.contains(&"Pin: no place in its assembly".to_owned()), "{left:?}");
    let error = with(&[&others, again]).unwrap_err().to_string();
    assert!(error.contains("Pin: no place in its assembly"), "{error}");

    // A solid beside the parts.
    let loose = "#60=MANIFOLD_SOLID_BREP('Shim',#38);\n#61=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#5,#60),#900);\n";
    let left = told(&[&pin, &others, loose]);
    assert!(left.contains(&"Shim: a solid that is in no part of the file".to_owned()), "{left:?}");
}

#[test]
fn a_mapped_shape_is_placed_too() {
    let mapped = "#205=REPRESENTATION_MAP(#5,#40);
#206=MAPPED_ITEM('',#205,#201);
#207=MAPPED_ITEM('',#205,#203);
#208=SHAPE_REPRESENTATION('',(#206,#207),#900);
";
    let all = made(&file(&[ROD, SEAMED, SHAPE, MM, PLACES, mapped, &product(210, "Both", 208)]));
    stand(&all);
    assert_eq!(all[0].0, "Rod");

    // Mirrored in the plane y = 0, which a placement cannot say.
    let over = mapped.replace("'',#205,#201", "'',#205,#209").replace("#207=", "#209=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',#4,#210,#200,1.,#211);\n#210=DIRECTION('',(0.,-1.,0.));\n#211=DIRECTION('',(0.,0.,1.));\n#207=");
    let all = made(&file(&[ROD, SEAMED, SHAPE, MM, PLACES, &over, &product(220, "Both", 208)]));
    stand(&all);
    is(&all[0].1, (3, 2), PI * 0.25, PI * 1.5);
}

/// A cylinder and a plane of B-splines are what they are. Bulge the plane, and it is free-form.
#[test]
fn splines_that_are_plain_and_that_are_not() {
    let w = 0.5f64.sqrt();
    let round = [(5, 0), (5, 5), (0, 5), (-5, 5), (-5, 0), (-5, -5), (0, -5), (5, -5), (5, 0)];
    let mut points = String::new();
    let (mut rows, mut weights) = (Vec::new(), Vec::new());
    for (i, (x, y)) in round.iter().enumerate() {
        for z in 0..2 {
            points += &format!("#{}=CARTESIAN_POINT('',({x}.,{y}.,{}.));\n", 300 + 2 * i + z, 10 * z);
        }
        rows.push(format!("(#{},#{})", 300 + 2 * i, 301 + 2 * i));
        weights.push(if i % 2 == 0 { "(1.,1.)".to_owned() } else { format!("({w:.15},{w:.15})") });
    }
    let side = format!(
        "#17=(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,({}),.UNSPECIFIED.,.T.,.F.,.F.)\
         B_SPLINE_SURFACE_WITH_KNOTS((3,2,2,2,3),(2,2),(0.,1.,2.,3.,4.),(0.,1.),.UNSPECIFIED.)\
         GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE());\n",
        rows.join(","),
        weights.join(","),
    );
    let top = |height: &str| {
        let mut out = String::new();
        for i in 0..9 {
            let z = if i == 4 { height } else { "10." };
            out += &format!("#{}=CARTESIAN_POINT('',({}.,{}.,{z}));\n", 330 + i, 8 * (i / 3) - 8, 8 * (i % 3) - 8);
        }
        out + "#16=BEZIER_SURFACE('',2,2,((#330,#331,#332),(#333,#334,#335),(#336,#337,#338)),.UNSPECIFIED.,.F.,.F.,.F.);\n"
    };
    let rod: String =
        ROD.lines().filter(|l| !l.starts_with("#16=") && !l.starts_with("#17=")).map(|l| format!("{l}\n")).collect();
    let all = made(&file(&[&rod, SEAMED, SHAPE, MM, &points, &side, &top("10.")]));
    is(&all[0].1, (3, 2), PI * 0.25, PI * 1.5);
    assert_eq!(
        all[0]
            .1
            .faces
            .iter()
            .filter(|f| matches!(all[0].1.solid.faces[f.source as usize].surface, Surface::Cylinder { .. }))
            .count(),
        1
    );
    assert_eq!(
        read(&file(&[&rod, SEAMED, SHAPE, MM, &points, &side, &top("12.")])).unwrap_err().to_string(),
        "A STEP file with faces that are not flat, cylindrical, conical, spherical or toroidal (1 of its 3: 1 free-form)",
    );
}

#[test]
fn says_what_the_whole_is() {
    let bytes =
        file(&[ROD, SEAMED, SHAPE, MM, &product(210, "Pin", 40).replace("'Pin','Pin',''", "'P-7',' Pin','of steel'")]);
    let [number, name, description] = ["P-7", "Pin", "of steel"].map(str::to_owned);
    assert_eq!(read(&bytes).unwrap().product, Product { number, name, description });
    assert_eq!(read(&file(&[ROD, SEAMED, SHAPE, MM])).unwrap().product, Product::default());
}

#[test]
fn says_who_made_it() {
    assert_eq!(read(&file(&[ROD, SEAMED, SHAPE, MM])).unwrap().author, "Nobody, Example Works, CAD 1.0");
}

/// What its numbers mean goes by the shape it is in.
#[test]
fn a_body_in_two_units_has_two_sizes() {
    let other = "#41=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#5,#39),#950);\n";
    let all = made(&file(&[ROD, SEAMED, SHAPE, other, MM, &INCH.replace("#90", "#95")]));
    assert_eq!(all.len(), 2);
    for (made, unit) in all.iter().zip([0.1, 2.54_f64]) {
        is(&made.1, (3, 2), PI * 250.0 * unit.powi(3), PI * 150.0 * unit.powi(2));
    }
}

/// Whatever is in a file, it ends, and soon.
#[test]
fn hostile_files_end_in_an_error() {
    let fails = |data: &[&str]| read(&file(data)).unwrap_err().to_string();
    // A part in itself, by way of another.
    let circle = "#300=REPRESENTATION_MAP(#5,#302);
#301=MAPPED_ITEM('',#300,#5);
#302=SHAPE_REPRESENTATION('',(#304),#900);
#303=REPRESENTATION_MAP(#5,#305);
#304=MAPPED_ITEM('',#303,#5);
#305=SHAPE_REPRESENTATION('',(#301),#900);
";
    assert!(fails(&[ROD, MM, circle]).contains("circle"));
    // Two of the one before, sixty times over.
    let mut twice = String::new();
    for i in 0..60 {
        let inner = if i == 0 { 40 } else { 1000 + 10 * i - 7 };
        let n = 1000 + 10 * i;
        twice += &format!(
            "#{n}=REPRESENTATION_MAP(#5,#{inner});\n#{}=MAPPED_ITEM('',#{n},#5);\n#{}=MAPPED_ITEM('',#{n},#6);\n\
             #{}=SHAPE_REPRESENTATION('',(#{},#{}),#900);\n",
            n + 1,
            n + 2,
            n + 3,
            n + 1,
            n + 2,
        );
    }
    assert_eq!(fails(&[ROD, SEAMED, SHAPE, MM, &twice]), "Its records name each other too many times to follow.");
    // Units, curves and surfaces that are told by themselves.
    let inch = INCH.replace("LENGTH_MEASURE( 25.4 ), #901", "LENGTH_MEASURE( 25.4 ), #904");
    fails(&[ROD, SEAMED, SHAPE, &inch]);
    fails(&[&ROD.replace("CIRCLE('',#5,5.)", "SURFACE_CURVE('',#7,(),.CURVE_3D.)"), SEAMED, SHAPE, MM]);
    fails(&[&ROD.replace("PLANE('',#5)", "OFFSET_SURFACE('',#15,1.,.F.)"), SEAMED, SHAPE, MM]);
    // Numbers that something could be made as long as: knots without end, and a degree.
    for curve in [
        "B_SPLINE_CURVE_WITH_KNOTS('',1,(#9,#9),.UNSPECIFIED.,.F.,.F.,(999999999,999999999),(0.,1.),.UNSPECIFIED.)",
        "B_SPLINE_CURVE_WITH_KNOTS('',999999999,(#9,#9),.UNSPECIFIED.,.F.,.F.,(999999999),(0.),.UNSPECIFIED.)",
        "QUASI_UNIFORM_CURVE('',999999999,(#9,#9),.UNSPECIFIED.,.F.,.F.)",
        "UNIFORM_CURVE('',999999999,(#9,#9),.UNSPECIFIED.,.F.,.F.)",
        "BEZIER_CURVE('',999999999,(#9,#9),.UNSPECIFIED.,.F.,.F.)",
    ] {
        let error = fails(&[&ROD.replace("CIRCLE('',#5,5.)", curve), SEAMED, SHAPE, MM]);
        assert_eq!(error, format!("#7 ({}) is not as it should be.", curve.split_once('(').unwrap().0));
    }
    for surface in ["QUASI_UNIFORM_SURFACE", "UNIFORM_SURFACE", "BEZIER_SURFACE"] {
        let surface = format!("{surface}('',1,999999999,((#9,#9),(#9,#9)),.UNSPECIFIED.,.F.,.F.,.F.)");
        fails(&[&ROD.replace("PLANE('',#5)", &surface), SEAMED, SHAPE, MM]);
    }
    // Many points in an edge, and again in every copy of its body.
    let edge = |points: usize| {
        let points = vec!["#9"; points].join(",");
        ROD.replace("CIRCLE('',#5,5.)", &format!("UNIFORM_CURVE('',1,({points}),.UNSPECIFIED.,.F.,.F.)"))
    };
    assert!(fails(&[&edge((1 << 18) + 1), SEAMED, SHAPE, MM]).contains("so many pieces"));
    let mut copies = "#300=REPRESENTATION_MAP(#5,#40);\n#302=SHAPE_REPRESENTATION('',(#301".to_owned();
    copies += &(1000..1200).map(|n| format!(",#{n}")).collect::<String>();
    copies += "),#900);\n#301=MAPPED_ITEM('',#300,#5);\n";
    copies += &(1000..1200).map(|n| format!("#{n}=MAPPED_ITEM('',#300,#5);\n")).collect::<String>();
    let error = fails(&[&edge(1 << 16), SEAMED, SHAPE, MM, &copies]);
    assert!(error.contains("so many pieces"), "{error}");
    assert!(fails(&[MM]).contains("no solid body"));
}

/// Every number and every reference changed once, and the file cut off everywhere: what still reads as
/// a body has to be one, and nothing else may happen than an error.
#[test]
fn changed_files_give_a_sound_body_or_an_error() {
    let whole = String::from_utf8(file(&[ROD, SEAMED, SHAPE, MM])).unwrap();
    let mut made = 0;
    let mut look = |text: &str| {
        for part in read(text.as_bytes()).map(|i| i.bodies).unwrap_or_default() {
            if let Ok((_, brep)) =
                part.outline.plan(&mut Registry::default()).and_then(|plan| plan.solid(|_| "f".into()))
            {
                made += 1;
                assert!(brep.volume > 0.0);
            }
        }
    };
    for (i, _) in whole.match_indices(|c: char| c.is_ascii_digit()).filter(|(i, _)| *i > 300) {
        for other in ["0", "7", "-", ".", "#"] {
            look(&format!("{}{other}{}", &whole[..i], &whole[i + 1..]));
        }
    }
    for (i, word) in whole.match_indices(".T.").chain(whole.match_indices(".F.")).collect::<Vec<_>>() {
        look(&format!("{}{}{}", &whole[..i], if word == ".T." { ".F." } else { ".T." }, &whole[i + 3..]));
    }
    for i in (0..whole.len()).step_by(7) {
        look(&whole[..i]);
    }
    assert!(made > 0);
}

#[test]
fn a_ring_has_no_edges() {
    let ring = "#1=CARTESIAN_POINT('',(0.,0.,0.));
#5=AXIS2_PLACEMENT_3D('',#1,$,$);
#6=TOROIDAL_SURFACE('',#5,20.,5.);
#7=CARTESIAN_POINT('',(25.,0.,0.));
#8=VERTEX_POINT('',#7);
#9=DIRECTION('',(0.,1.,0.));
#10=DIRECTION('',(1.,0.,0.));
#11=CARTESIAN_POINT('',(20.,0.,0.));
#12=AXIS2_PLACEMENT_3D('',#11,#9,#10);
#13=CIRCLE('',#5,25.);
#14=CIRCLE('',#12,5.);
#15=EDGE_CURVE('',#8,#8,#13,.T.);
#16=EDGE_CURVE('',#8,#8,#14,.T.);
#17=ORIENTED_EDGE('',*,*,#15,.T.);
#18=ORIENTED_EDGE('',*,*,#16,.F.);
#19=ORIENTED_EDGE('',*,*,#15,.F.);
#20=ORIENTED_EDGE('',*,*,#16,.T.);
#21=EDGE_LOOP('',(#17,#18,#19,#20));
#22=FACE_BOUND('',#21,.T.);
#23=ADVANCED_FACE('',(#22),#6,.T.);
#24=CLOSED_SHELL('',(#23));
#39=MANIFOLD_SOLID_BREP('',#24);
";
    let all = made(&file(&[ring, SHAPE, MM]));
    is(&all[0].1, (1, 0), TAU * 2.0 * PI * 0.25, TAU * 2.0 * TAU * 0.5);
}
