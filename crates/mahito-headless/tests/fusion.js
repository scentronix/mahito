// As much of Fusion as `push` and `pull` need for a part that is imported. A body is what was said when it
// was made, with the next of `measures`: nothing here knows any geometry.
(measures) => {
  const log = [];
  const bag = (items, more = {}) => ({ get count() { return items.length; }, item: (i) => items[i], toArray: () => [...items], ...more });
  const is = (type, more) => ({ objectType: `adsk::fusion::${type}`, ...more });
  const attributes = () => {
    const all = new Map();
    return { add(group, name, value) { all.set(`${group} ${name}`, { value }); }, itemByName: (group, name) => all.get(`${group} ${name}`) ?? null };
  };
  const point = (x, y, z) => ({ x, y, z });
  let ids = 0, count = 0;
  const materials = [], material = (name, value) => { materials.push({ name, materialProperties: { itemById: () => ({ value }) } }); return materials.at(-1); };
  material("Steel", 7850);

  const core = {
    Vector3D: { create: point }, ValueInput: {}, Matrix3D: { create: () => ({ setWithArray(a) { this.a = a; }, asArray() { return this.a; } }) },
    Line3D: { create: () => is("Line3D") },
    Circle3D: { createByCenter: (center, normal, radius) => is("Circle3D", { center, normal, radius }) },
    Arc3D: { createByCenter: (center, normal, referenceVector, radius, startAngle, endAngle) => is("Arc3D", { center, normal, referenceVector, radius, startAngle, endAngle }) },
    Ellipse3D: { create: (center, normal, majorAxis, majorRadius, minorRadius) => is("Ellipse3D", { center, normal, majorAxis, majorRadius, minorRadius }) },
    EllipticalArc3D: { create: (center, normal, majorAxis, majorRadius, minorRadius, startAngle, endAngle) => is("EllipticalArc3D", { center, normal, majorAxis, majorRadius, minorRadius, startAngle, endAngle }) },
    NurbsCurve3D: { createNonRational: (points, degree, knots) => is("NurbsCurve3D", { getData: () => [true, points, degree, knots, false, [], false] }) },
    Plane: { create: (origin, normal) => is("Plane", { origin, normal }) },
    Cylinder: { create: (origin, axis, radius) => is("Cylinder", { origin, axis, radius }) },
    Cone: { create: (origin, axis, radius, halfAngle) => is("Cone", { origin, axis, radius, halfAngle }) },
    Sphere: { create: (origin, radius) => is("Sphere", { origin, radius }) },
    Torus: { create: (origin, axis, majorRadius, minorRadius) => is("Torus", { origin, axis, majorRadius, minorRadius }) },
  };

  // Where an arc is half way. What Fusion answers for a point on an edge is on the edge, so this has to be.
  const middle = (c, from, to) => {
    if (c.startAngle === undefined) return from;
    const { center: o, normal: n, startAngle, endAngle } = c, x = c.referenceVector ?? c.majorAxis, a = (startAngle + endAngle) / 2;
    const y = { x: n.y * x.z - n.z * x.y, y: n.z * x.x - n.x * x.z, z: n.x * x.y - n.y * x.x };
    const [p, q] = [(c.majorRadius ?? c.radius) * Math.cos(a), (c.minorRadius ?? c.radius) * Math.sin(a)];
    return point(...["x", "y", "z"].map((k) => o[k] + x[k] * p + y[k] * q));
  };
  const adder = (list, make) => ({ add(...args) { const made = make(...args); list.push(made); return made; } });
  const BRepBodyDefinition = {
    create() {
      const lumps = [], edges = [];
      return {
        createVertexDefinition: (geometry) => ({ geometry, tempId: ids++ }),
        createEdgeDefinitionByCurve(startVertex, endVertex, geometry) {
          const edge = { startVertex, endVertex, geometry, tempId: ids++, isDegenerate: false, pointOnEdge: middle(geometry, startVertex.geometry, endVertex.geometry) };
          edges.push(edge);
          return edge;
        },
        lumpDefinitions: adder(lumps, () => {
          const shells = [];
          return {
            shells,
            shellDefinitions: adder(shells, () => {
              const faces = [];
              return {
                faces: bag(faces),
                faceDefinitions: adder(faces, (geometry, isParamReversed) => {
                  const loops = [];
                  return {
                    geometry, isParamReversed, loops: bag(loops),
                    loopDefinitions: adder(loops, () => {
                      const coEdges = [];
                      return { coEdges: bag(coEdges), bRepCoEdgeDefinitions: adder(coEdges, (edge, isOpposedToEdge) => ({ edge, isOpposedToEdge })) };
                    }),
                  };
                }),
              };
            }),
          };
        }),
        outcomeInfo: ['{"description": "body ID", "code": 4}'],
        createBody() {
          const shells = lumps.flatMap((l) => l.shells), all = shells.flatMap((s) => s.faces.toArray());
          // As Fusion has it: a cone that ends in its tip gets an edge there.
          const tips = all.filter((f) => f.geometry.objectType.endsWith("Cone") && f.loops.count === 1);
          const { volume, area, centre } = measures[count++], tip = { isDegenerate: true, geometry: null };
          return is("BRepBody", {
            name: "Body1", isSolid: true, material: materials[0], lumps: bag(lumps), shells: bag(shells), faces: bag(all), edges: bag([...edges, ...tips.map(() => tip)]),
            volume, area, getPhysicalProperties: () => ({ centerOfMass: point(...centre), volume }),
          });
        },
      };
    },
  };

  const items = [];
  const timeline = { get count() { return items.length; }, get markerPosition() { return items.length; }, set markerPosition(i) {}, item: (i) => items[i], moveToEnd() {} };
  const step = (entity) => {
    entity.timelineObject = { index: items.length, rollTo() {} };
    items.push({ entity, name: entity.name, isSuppressed: false, rollTo() {} });
    return entity;
  };
  const component = (name) => {
    const occurrences = [], bodies = [];
    let editing = null;
    const own = {
      name, id: name, partNumber: "2026-12-31-00-58-52-199", description: "", attributes: attributes(),
      set material(of) { for (const it of [...bodies, ...occurrences]) it.material = of; },
      occurrences: {
        addNewComponent(matrix) {
          const made = component(`Component${items.length}`);
          all.push(made);
          occurrences.push(made);
          return step(is("Occurrence", { get name() { return `${made.name}:1`; }, component: made, sourceComponent: own, initialTransform: matrix, isGroundToParent: true, isGrounded: false }));
        },
      },
      bRepBodies: {
        toArray: () => [...bodies],
        add(body, base) {
          if (editing !== base) throw new Error("the feature is not being edited");
          body.parentComponent = { id: name };
          bodies.push(body); base.sourceBodies.push(body);
          log.push("body");
          return body;
        },
      },
      features: {
        baseFeatures: {
          add() {
            const base = is("BaseFeature", {
              name: "BaseFeature1", sourceBodies: [], attributes: attributes(), parentComponent: own,
              startEdit() { editing = base; log.push("start"); }, finishEdit() { editing = null; log.push(`finish ${base.sourceBodies.map((b) => b.name)}`); },
            });
            return step(base);
          },
        },
      },
    };
    return own;
  };
  const root = component("root"), all = [root];
  const design = {
    designType: 1, timeline, attributes: attributes(), allComponents: bag(all), userParameters: bag([]), allParameters: { itemByName: () => null },
    materials: bag(materials, { addByCopy: (of, name) => material(name, of.materialProperties.itemById().value) }),
    fusionUnitsManager: { defaultLengthUnits: "mm" },
  };
  const adsk = {
    core,
    fusion: {
      BRepBodyDefinition, FeatureOperations: {}, DesignTypes: { ParametricDesignType: 1 }, CalculationAccuracy: { VeryHighCalculationAccuracy: 3 },
    },
  };
  return { log, adsk, design, root, point };
}
