"""A design for `pull` to read: two plates on each other in the root component, `low` of aluminium and
`high` of steel, and a plastic `peg`, a hole through all that cuts only `high`, three joints of which two
have limits or a rest position, and a part `lid` with a plastic body that is called `low` too.

It is as far as `pull` looks, and as odd as Fusion where it matters: the bodies of a hole can only be
asked for while the timeline is rolled to before it, and the joints are in a closed group."""

import adsk.core
import adsk.fusion

for name, values in {
    "DesignTypes": {"DirectDesignType": 0, "ParametricDesignType": 1},
    "CalculationAccuracy": {"HighCalculationAccuracy": 2, "VeryHighCalculationAccuracy": 3},
    "FeatureOperations": {"NewBodyFeatureOperation": 3},
    "HoleTypes": {"SimpleHoleType": 0, "CounterboreHoleType": 1, "CountersinkHoleType": 2},
    "HoleTapTypes": {"SimpleHoleTapType": 0, "ClearanceHoleTapType": 1},
    "JointTypes": {"RigidJointType": 0, "RevoluteJointType": 1, "SliderJointType": 2},
    "JointKeyPointTypes": {"CenterKeyPoint": 3},
}.items():
    setattr(adsk.fusion, name, type(name, (), {"__module__": "adsk.fusion", **values}))


def make(kind, base=None, methods=None, **values):
    """An object of a class of the API's called `kind`, with these properties and methods."""
    members = {name: property(lambda self, name=name: self._values[name]) for name in values}
    for name, method in (methods or {}).items():
        method.__name__ = name  # a lambda is what SWIG calls on the class
        members[name] = method
    members["__module__"] = "adsk.fusion"
    made = type(kind, (base or adsk.core.Base,), members)()
    made._values = values
    return made


def many(*items):
    return make("Collection", methods={"item": lambda self, i: items[i]}, count=len(items))


def point(x, y, z=0.0):
    return adsk.core.Point3D.create(float(x), float(y), float(z))


def quantity(name, expression, value):
    return make("ModelParameter", name=name, expression=expression, value=value)


def design(bare=False):
    """With `bare` the peg is made of nothing."""
    marker = [0]  # how many features of the timeline are worked out

    def material(name, density):
        found = density and make("FloatProperty", value=density)
        return make("Material", name=name, materialProperties=make("Properties", methods={"itemById": lambda self, id: found}))

    def body(name, z, material):
        props = make("PhysicalProperties", centerOfMass=point(2, 2, z), volume=16.0)
        return make(
            "BRepBody",
            methods={"getPhysicalProperties": lambda self, accuracy: props},
            name=name,
            isSolid=True,
            faces=many(*[None] * 6),
            parentComponent=None,  # filled in below
            material=material,
        )

    # Steel as a German Fusion calls it, one that nothing is made of, and one without a density.
    materials = [material("Aluminum AlSi10Mg", 2670.0), material("ABS Plastic", 1060.0), material("Stahl", 7850.0), material("Resin", 1180.5), material("Gel", None)]
    aluminium, plastic, steel, *_ = materials
    low, high, peg, other = body("low", 0.5, aluminium), body("high", 1.5, steel), body("peg", 2.5, None if bare else plastic), body("low", 3.5, plastic)
    planes = {f"{name}ConstructionPlane": make("ConstructionPlane") for name in ("xY", "xZ", "yZ")}

    def given(name):
        """As a push left it: what comes next in the component is of this material."""
        noted = {"material": make("Attribute", value=name)}
        return make("Attributes", methods={"itemByName": lambda self, group, key: noted.get(key)})

    root = make("Component", id="root", name="two plates", bRepBodies=many(low, high, peg), attributes=given("Gel"), **planes)
    lid = make("Component", id="lid", name="lid", bRepBodies=many(other), attributes=given("ABS Plastic"))
    low._values["parentComponent"] = high._values["parentComponent"] = peg._values["parentComponent"] = root
    other._values["parentComponent"] = lid
    placed = make(
        "Occurrence",
        name="lid:1",
        component=lid,
        sourceComponent=root,
        timelineObject=None,
        initialTransform=make("Matrix3D", methods={"asArray": lambda self: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]}),
        isGroundToParent=False,
        isGrounded=False,
    )

    def item(index, entity):
        def roll(self, before):
            marker[0] = index if before else index + 1

        made = make("TimelineObject", methods={"rollTo": roll}, entity=entity, isSuppressed=False, name=entity.name, index=index)
        entity._values["timelineObject"] = made
        return made

    def sketched(x, y):
        return make("SketchPoint", geometry=point(x, y), isFixed=False, parentSketch=None)

    origin, centre = sketched(0, 0), sketched(2, 2)
    sketch = make(
        "Sketch",
        name="Sketch1",
        parentComponent=root,
        timelineObject=None,
        referencePlane=planes["xYConstructionPlane"],
        originPoint=origin,
        sketchPoints=many(origin, centre),
        sketchCurves=many(),
        geometricConstraints=many(),
        sketchDimensions=many(),
        origin=point(0, 0, 2),
        xDirection=point(1, 0),
        yDirection=point(0, 1),
    )
    centre._values["parentSketch"] = sketch

    class Hole(adsk.core.Base):
        __module__ = "adsk.fusion"

        @property
        def participantBodies(self):
            if marker[0] != 1:
                raise RuntimeError("3 : Didn't roll editing feature back")
            return many(high)

    hole = make(
        "HoleFeature",
        base=Hole,
        name="Hole1",
        parentComponent=root,
        timelineObject=None,
        holePositionDefinition=make("SketchPointHolePositionDefinition", sketchPoint=centre),
        extentDefinition=make("ThroughAllExtentDefinition"),
        holeDiameter=quantity("d1", "10 mm", 1.0),
        tipAngle=quantity("d2", "118 deg", 2.0594885),
        holeType=0,
        holeTapType=0,
    )

    def joint(name, kind, **limited):
        end = make(
            "JointGeometry",
            entityOne=make("BRepFace", pointOnFace=point(1, 1, 1), body=low),
            keyPointType=3,
        )
        flags = ("isMinimumValueEnabled", "isMaximumValueEnabled", "isRestValueEnabled")
        limits = make("JointLimits", **{flag: limited.get(flag, False) for flag in flags})
        if kind == "Revolute":
            motion = make("RevoluteJointMotion", jointType=1, rotationAxis=2, rotationValue=0.0, rotationLimits=limits)
        else:
            motion = make("SliderJointMotion", jointType=2, slideDirection=2, slideValue=0.0, slideLimits=limits)
        return make(
            "Joint",
            name=name,
            parentComponent=root,
            timelineObject=None,
            jointMotion=motion,
            geometryOrOriginOne=end,
            geometryOrOriginTwo=end,
            occurrenceOne=None,
            occurrenceTwo=None,
            offset=quantity(f"{name} offset", "0 mm", 0.0),
            angle=quantity(f"{name} angle", "0 deg", 0.0),
            isFlipped=False,
        )

    items = [
        item(0, sketch),
        item(1, hole),
        item(2, joint("Revolute 1", "Revolute", isMaximumValueEnabled=True)),
        item(3, joint("Slider 2", "Slider", isRestValueEnabled=True)),
        item(4, joint("Revolute 3", "Revolute")),
        item(5, placed),
    ]
    marker[0] = len(items)

    class TimelineGroup(adsk.core.Base):
        """The joints, in a closed group: that is one step, for the marker too."""

        __module__ = "adsk.fusion"
        closed = True

        @property
        def isCollapsed(self):
            return self.closed

        @isCollapsed.setter
        def isCollapsed(self, value):
            self.closed = value

    group, first, after = TimelineGroup(), 2, 5

    class Timeline(adsk.core.Base):
        __module__ = "adsk.fusion"

        @property
        def timelineGroups(self):
            return many(group)

        @property
        def count(self):
            return len(self.steps())

        def steps(self):
            return items[:first] + [group] + items[after:] if group.closed else items

        def item(self, i):
            return self.steps()[i]

        @property
        def markerPosition(self):
            return marker[0] - (len(items) - self.count if marker[0] >= after else 0)

        @markerPosition.setter
        def markerPosition(self, value):
            marker[0] = value

    Timeline.__name__ = "Timeline"
    return make(
        "Design",
        base=adsk.fusion.Design,
        designType=1,
        rootComponent=root,
        allComponents=many(root, lid),
        materials=many(*materials),
        userParameters=many(),
        timeline=Timeline(),
        fusionUnitsManager=make("FusionUnitsManager", defaultLengthUnits="mm"),
    )
