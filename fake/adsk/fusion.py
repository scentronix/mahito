"""Fake `adsk.fusion`. See the package docstring."""

from .core import (
    Application,
    Base,
    DataFile,
    Document,
    GeneralPreferences,
    ObjectVector,
    Point3D,
    Preferences,
    UserInterface,
    ValueInput,
    Viewport,
    _need,
    _new,
)

_next_id = [0]


def _entity(cls, **fields):
    _next_id[0] += 1
    return _new(cls, _id=_next_id[0], **fields)


class FeatureOperations(object):
    JoinFeatureOperation = 0
    CutFeatureOperation = 1
    IntersectFeatureOperation = 2
    NewBodyFeatureOperation = 3
    NewComponentFeatureOperation = 4


class DesignTypes(object):
    DirectDesignType = 0
    ParametricDesignType = 1


class _Collection(Base):
    """`count`, `item` and `itemByName`, as nearly every Fusion collection has them."""

    def item(self, index):
        _need(index, int, type(self).__name__ + "_item", 2)
        return self._items[index] if 0 <= index < len(self._items) else None

    def itemByName(self, name):
        _need(name, str, type(self).__name__ + "_itemByName", 2)
        return next((item for item in self._items if item._name == name), None)

    def _get_count(self):
        return len(self._items)

    # Fusion's collections can be looped over from Python, as these can.
    def __iter__(self):
        return iter(list(self._items))

    def __len__(self):
        return len(self._items)


_Collection.count = property(_Collection._get_count)


class ConstructionPlane(Base):
    def _get_name(self):
        return self._name


ConstructionPlane.name = property(ConstructionPlane._get_name)


class SketchLine(Base):
    def _get_length(self):
        return self._length


SketchLine.length = property(SketchLine._get_length)


class Profile(Base):
    def _get_area(self):
        return self._area


Profile.area = property(Profile._get_area)


class Profiles(_Collection):
    pass


class SketchLines(_Collection):
    def addTwoPointRectangle(self, pointOne, pointTwo):
        _need(pointOne, Point3D, "SketchLines_addTwoPointRectangle", 2)
        _need(pointTwo, Point3D, "SketchLines_addTwoPointRectangle", 3)
        width = abs(pointTwo._x - pointOne._x)
        height = abs(pointTwo._y - pointOne._y)
        if width == 0 or height == 0:
            raise RuntimeError("3 : the rectangle has no area")
        lines = [_entity(SketchLine, _length=side) for side in (width, height, width, height)]
        self._items.extend(lines)
        self._sketch._profiles._items.append(_entity(Profile, _area=width * height, _name=""))
        return lines


class SketchCurves(Base):
    def _get_sketchLines(self):
        return self._lines


SketchCurves.sketchLines = property(SketchCurves._get_sketchLines)


class Sketch(Base):
    def deleteMe(self):
        self._valid = False
        self._owner._items.remove(self)
        self._design._timeline._remove(self)
        return True

    def _get_name(self):
        return self._name

    def _set_name(self, value):
        _need(value, str, "Sketch__set_name", 2)
        self._name = value

    def _get_sketchCurves(self):
        return self._curves

    def _get_profiles(self):
        return self._profiles

    def _get_isVisible(self):
        return self._visible

    def _set_isVisible(self, value):
        _need(value, bool, "Sketch__set_isVisible", 2)
        self._visible = value


Sketch.name = property(Sketch._get_name, Sketch._set_name)
Sketch.sketchCurves = property(Sketch._get_sketchCurves)
Sketch.profiles = property(Sketch._get_profiles)
Sketch.isVisible = property(Sketch._get_isVisible, Sketch._set_isVisible)


class Sketches(_Collection):
    def add(self, planarEntity, occurrenceForCreation=None):
        _need(planarEntity, ConstructionPlane, "Sketches_add", 2)
        sketch = _entity(Sketch, _name=f"Sketch{len(self._items) + 1}", _visible=True, _owner=self,
                         _design=self._design)
        sketch._profiles = _new(Profiles, _items=[])
        lines = _new(SketchLines, _items=[], _sketch=sketch)
        sketch._curves = _new(SketchCurves, _lines=lines)
        self._items.append(sketch)
        self._design._timeline._add(sketch)
        return sketch


class BRepBody(Base):
    def _get_name(self):
        return self._name

    def _set_name(self, value):
        _need(value, str, "BRepBody__set_name", 2)
        self._name = value

    def _get_volume(self):
        return self._volume


BRepBody.name = property(BRepBody._get_name, BRepBody._set_name)
BRepBody.volume = property(BRepBody._get_volume)


class BRepBodies(_Collection):
    pass


class ExtrudeFeatureInput(Base):
    def setDistanceExtent(self, isSymmetric, distance):
        _need(isSymmetric, bool, "ExtrudeFeatureInput_setDistanceExtent", 2)
        _need(distance, ValueInput, "ExtrudeFeatureInput_setDistanceExtent", 3)
        self._distance = distance._real
        return True


class ExtrudeFeature(Base):
    def _get_name(self):
        return self._name

    def _get_bodies(self):
        return self._bodies


ExtrudeFeature.name = property(ExtrudeFeature._get_name)
ExtrudeFeature.bodies = property(ExtrudeFeature._get_bodies)


class ExtrudeFeatures(_Collection):
    def createInput(self, profile, operation):
        _need(profile, Profile, "ExtrudeFeatures_createInput", 2)
        _need(operation, int, "ExtrudeFeatures_createInput", 3)
        return _new(ExtrudeFeatureInput, _profile=profile, _operation=operation, _distance=None)

    def add(self, input):
        _need(input, ExtrudeFeatureInput, "ExtrudeFeatures_add", 2)
        if input._distance is None:
            raise RuntimeError("3 : the extent of the extrude is not defined")
        bodies = self._component._bodies
        body = _entity(BRepBody, _name=f"Body{len(bodies._items) + 1}",
                       _volume=input._profile._area * abs(input._distance))
        bodies._items.append(body)
        feature = _entity(ExtrudeFeature, _name=f"Extrude{len(self._items) + 1}",
                          _bodies=_new(BRepBodies, _items=[body]))
        self._items.append(feature)
        self._design._timeline._add(feature)
        return feature


class Features(Base):
    def _get_extrudeFeatures(self):
        return self._extrudes


Features.extrudeFeatures = property(Features._get_extrudeFeatures)


class JointTypes(object):
    RigidJointType = 0
    RevoluteJointType = 1
    SliderJointType = 2


class JointDirections(object):
    XAxisJointDirection = 0
    YAxisJointDirection = 1
    ZAxisJointDirection = 2


class RevoluteJointMotion(Base):
    def _get_jointType(self):
        return JointTypes.RevoluteJointType

    def _get_rotationValue(self):
        return self._angle

    def _set_rotationValue(self, value):
        _need(value, (int, float), "RevoluteJointMotion_rotationValue_set", 2)
        self._angle = float(value)


RevoluteJointMotion.jointType = property(RevoluteJointMotion._get_jointType)
RevoluteJointMotion.rotationValue = property(RevoluteJointMotion._get_rotationValue, RevoluteJointMotion._set_rotationValue)


class JointInput(Base):
    def setAsRevoluteJointMotion(self, rotationAxis, customRotationAxisEntity=None):
        _need(rotationAxis, int, "JointInput_setAsRevoluteJointMotion", 2)
        self._motion = _new(RevoluteJointMotion, _angle=0.0)
        return True


class Joint(Base):
    def _get_name(self):
        return self._name

    def _set_name(self, value):
        _need(value, str, "Joint_name_set", 2)
        self._name = value

    def _get_jointMotion(self):
        return self._motion

    def _get_parentComponent(self):
        return self._component

    def _get_healthState(self):
        return 0


Joint.name = property(Joint._get_name, Joint._set_name)
Joint.jointMotion = property(Joint._get_jointMotion)
Joint.parentComponent = property(Joint._get_parentComponent)
Joint.healthState = property(Joint._get_healthState)


class Joints(_Collection):
    def createInput(self, geometryOrOriginOne, geometryOrOriginTwo):
        _need(geometryOrOriginOne, Base, "Joints_createInput", 2)
        _need(geometryOrOriginTwo, Base, "Joints_createInput", 3)
        return _new(JointInput, _motion=None)

    def add(self, input):
        _need(input, JointInput, "Joints_add", 2)
        if input._motion is None:
            raise RuntimeError("3 : the joint has no motion")
        joint = _entity(Joint, _name="Rev%d" % (len(self._items) + 1), _motion=input._motion, _component=self._component)
        self._items.append(joint)
        self._design._timeline._add(joint)
        return joint


class Component(Base):
    def _get_joints(self):
        return self._joints

    def _get_allJoints(self):
        return ObjectVector(self._joints._items)  # no `count`, no `item`: not a collection

    def _get_name(self):
        return self._name

    def _set_name(self, value):
        self._name = value

    def _get_sketches(self):
        return self._sketches

    def _get_features(self):
        return self._features

    def _get_bRepBodies(self):
        return self._bodies

    def _get_xYConstructionPlane(self):
        return self._xy


Component.name = property(Component._get_name, Component._set_name)
Component.sketches = property(Component._get_sketches)
Component.features = property(Component._get_features)
Component.bRepBodies = property(Component._get_bRepBodies)
Component.xYConstructionPlane = property(Component._get_xYConstructionPlane)
Component.joints = property(Component._get_joints)
Component.allJoints = property(Component._get_allJoints)


class FeatureHealthStates(object):
    HealthyFeatureHealthState = 0
    WarningFeatureHealthState = 1
    ErrorFeatureHealthState = 2


class TimelineObject(Base):
    def _get_name(self):
        return self._entity._name

    def _get_entity(self):
        return self._entity

    def _get_index(self):
        return self._timeline._items.index(self)

    def _get_healthState(self):
        return self._health

    def _get_errorOrWarningMessage(self):
        return self._message


TimelineObject.name = property(TimelineObject._get_name)
TimelineObject.entity = property(TimelineObject._get_entity)
TimelineObject.index = property(TimelineObject._get_index)
TimelineObject.healthState = property(TimelineObject._get_healthState)
TimelineObject.errorOrWarningMessage = property(TimelineObject._get_errorOrWarningMessage)


class Timeline(_Collection):
    def _add(self, entity):
        self._items.append(_new(TimelineObject, _entity=entity, _timeline=self, _health=0, _message="", _name=entity._name))

    def _remove(self, entity):
        self._items[:] = [item for item in self._items if item._entity is not entity]

    def _get_markerPosition(self):
        return len(self._items)


Timeline.markerPosition = property(Timeline._get_markerPosition)


class UserParameter(Base):
    def _get_name(self):
        return self._name

    def _get_expression(self):
        return self._expression

    def _set_expression(self, value):
        _need(value, str, "UserParameter__set_expression", 2)
        self._expression = value

    def _get_unit(self):
        return self._unit

    def _get_comment(self):
        return self._comment


UserParameter.name = property(UserParameter._get_name)
UserParameter.expression = property(UserParameter._get_expression, UserParameter._set_expression)
UserParameter.unit = property(UserParameter._get_unit)
UserParameter.comment = property(UserParameter._get_comment)


class UserParameters(_Collection):
    def add(self, name, value, units, comment):
        _need(name, str, "UserParameters_add", 2)
        _need(value, ValueInput, "UserParameters_add", 3)
        _need(units, str, "UserParameters_add", 4)
        _need(comment, str, "UserParameters_add", 5)
        expression = value._text if value._text is not None else str(value._real)
        parameter = _entity(UserParameter, _name=name, _expression=expression, _unit=units, _comment=comment)
        self._items.append(parameter)
        return parameter


class Components(_Collection):
    pass


class UnitsManager(Base):
    def _get_defaultLengthUnits(self):
        return "mm"


UnitsManager.defaultLengthUnits = property(UnitsManager._get_defaultLengthUnits)


class STEPExportOptions(Base):
    def _get_filename(self):
        return self._filename

    def _set_filename(self, value):
        self._filename = value


STEPExportOptions.filename = property(STEPExportOptions._get_filename, STEPExportOptions._set_filename)


class FusionArchiveExportOptions(STEPExportOptions):
    pass


class ExportManager(Base):
    def createSTEPExportOptions(self, filename, geometry=None):
        _need(filename, str, "ExportManager_createSTEPExportOptions", 2)
        return _new(STEPExportOptions, _filename=filename)

    def createFusionArchiveExportOptions(self, filename, geometry=None):
        _need(filename, str, "ExportManager_createFusionArchiveExportOptions", 2)
        return _new(FusionArchiveExportOptions, _filename=filename, _design=self._design)

    def execute(self, exportOptions):
        _need(exportOptions, (STEPExportOptions, FusionArchiveExportOptions), "ExportManager_execute", 2)
        if isinstance(exportOptions, FusionArchiveExportOptions):
            import copy
            import pickle

            with open(exportOptions._filename, "wb") as out:
                pickle.dump(copy.deepcopy(exportOptions._design), out)
            return True
        with open(exportOptions._filename, "w") as out:
            out.write("ISO-10303-21; fake\n")
        return True


class Design(Base):
    def _get_rootComponent(self):
        return self._root

    def _get_timeline(self):
        return self._timeline

    def _get_exportManager(self):
        return self._exports

    def _get_designType(self):
        return DesignTypes.ParametricDesignType

    def _get_allComponents(self):
        return _new(Components, _items=[self._root])

    def _get_userParameters(self):
        return self._parameters

    def _get_allParameters(self):
        return self._parameters

    def _get_unitsManager(self):
        return _new(UnitsManager)

    def _get_activeComponent(self):
        return self._root

    def _get_productType(self):
        return "DesignProductType"


Design.allComponents = property(Design._get_allComponents)
Design.userParameters = property(Design._get_userParameters)
Design.allParameters = property(Design._get_allParameters)
Design.unitsManager = property(Design._get_unitsManager)
Design.activeComponent = property(Design._get_activeComponent)
Design.productType = property(Design._get_productType)
Design.parentDocument = property(
    lambda self: next((document for document in Application._instance._documents if document._design is self), None))
Design.rootComponent = property(Design._get_rootComponent)
Design.timeline = property(Design._get_timeline)
Design.exportManager = property(Design._get_exportManager)
Design.designType = property(Design._get_designType)
Design.cast = lambda arg: arg if isinstance(arg, Design) else None


def new_design(name="Untitled"):
    """An empty parametric design, as a new document has."""
    design = _entity(Design)
    design._timeline = _new(Timeline, _items=[])
    design._exports = _new(ExportManager, _design=design)
    design._parameters = _new(UserParameters, _items=[])
    root = _entity(Component, _name=name)
    root._xy = _entity(ConstructionPlane, _name="XY")
    root._bodies = _new(BRepBodies, _items=[])
    root._sketches = _new(Sketches, _items=[], _design=design)
    root._joints = _new(Joints, _items=[], _component=root, _design=design)
    root._features = _new(Features, _extrudes=_new(ExtrudeFeatures, _items=[], _component=root, _design=design))
    design._root = root
    return design


def new_application():
    """A fresh fake Fusion with one empty design open. Returns the Application."""
    from . import core

    app = core._new_application()
    app._new_design = new_design
    app._open(new_design(), "Untitled")
    return app
