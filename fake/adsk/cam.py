"""Fake `adsk.cam`. See the package docstring.

Enough of the Manufacture workspace for Mahito's CAM commands: setups, operations whose
toolpaths take a few turns of the event loop to compute, a library of post processors, and NC
programs that write a file when posted.
"""

import os

from .core import Base, ObjectVector, _need, _new
from .fusion import _Collection, _entity


class OperationTypes(object):
    MillingOperation = 0
    TurningOperation = 1


class OperationStates(object):
    IsValidOperationState = 0
    IsInvalidOperationState = 1
    SuppressedOperationState = 2
    NoToolpathOperationState = 3


class LibraryLocations(object):
    LocalLibraryLocation = 0
    CloudLibraryLocation = 1
    Fusion360LibraryLocation = 4


class _Value(Base):
    def _get_value(self):
        return self._held

    def _set_value(self, value):
        self._held = value


_Value.value = property(_Value._get_value, _Value._set_value)


class CAMParameter(Base):
    def _get_name(self):
        return self._name

    def _get_value(self):
        return self._value

    def _get_expression(self):
        return str(self._value._held)

    def _set_expression(self, value):
        _need(value, str, "CAMParameter_expression_set", 2)
        self._value._held = value


CAMParameter.name = property(CAMParameter._get_name)
CAMParameter.value = property(CAMParameter._get_value)
CAMParameter.expression = property(CAMParameter._get_expression, CAMParameter._set_expression)


class CAMParameters(_Collection):
    pass


def _parameters(**values):
    return _new(CAMParameters, _items=[
        _new(CAMParameter, _name=name, _value=_new(_Value, _held=value)) for name, value in values.items()])


class Operation(Base):
    def _get_name(self):
        return self._name

    def _set_name(self, value):
        self._name = value

    def _get_strategy(self):
        return self._strategy

    def _get_hasToolpath(self):
        return self._toolpath is not None

    def _get_isToolpathValid(self):
        return self._toolpath == "valid"

    def _get_operationState(self):
        if self._toolpath is None:
            return OperationStates.NoToolpathOperationState
        return OperationStates.IsValidOperationState if self._toolpath == "valid" else OperationStates.IsInvalidOperationState

    def _get_hasWarning(self):
        return bool(self._warning)

    def _get_warning(self):
        return self._warning

    def _get_hasError(self):
        return bool(self._error)

    def _get_error(self):
        return self._error

    def _get_isSuppressed(self):
        return False

    def _get_parentSetup(self):
        return self._setup


Operation.name = property(Operation._get_name, Operation._set_name)
Operation.strategy = property(Operation._get_strategy)
Operation.hasToolpath = property(Operation._get_hasToolpath)
Operation.isToolpathValid = property(Operation._get_isToolpathValid)
Operation.operationState = property(Operation._get_operationState)
Operation.hasWarning = property(Operation._get_hasWarning)
Operation.warning = property(Operation._get_warning)
Operation.hasError = property(Operation._get_hasError)
Operation.error = property(Operation._get_error)
Operation.isSuppressed = property(Operation._get_isSuppressed)
Operation.parentSetup = property(Operation._get_parentSetup)


class OperationInput(Base):
    def _get_displayName(self):
        return self._name

    def _set_displayName(self, value):
        _need(value, str, "OperationInput_displayName_set", 2)
        self._name = value


OperationInput.displayName = property(OperationInput._get_displayName, OperationInput._set_displayName)


class Operations(_Collection):
    def createInput(self, strategy):
        _need(strategy, str, "Operations_createInput", 2)
        return _new(OperationInput, _strategy=strategy, _name=strategy)

    def add(self, input):
        _need(input, OperationInput, "Operations_add", 2)
        # A strategy named "broken" stands for an operation Fusion cannot compute.
        operation = _entity(Operation, _name=input._name, _strategy=input._strategy, _toolpath=None, _warning="",
                            _error="", _setup=self._setup)
        self._items.append(operation)
        return operation


class Setup(Base):
    def deleteMe(self):
        self._cam._setups._items.remove(self)
        return True

    def _get_name(self):
        return self._name

    def _set_name(self, value):
        _need(value, str, "Setup_name_set", 2)
        self._name = value

    def _get_operations(self):
        return self._operations

    def _get_allOperations(self):
        return _new(_Collection, _items=list(self._operations._items))

    def _get_operationType(self):
        return self._kind


Setup.name = property(Setup._get_name, Setup._set_name)
Setup.operations = property(Setup._get_operations)
Setup.allOperations = property(Setup._get_allOperations)
Setup.operationType = property(Setup._get_operationType)


class SetupInput(Base):
    pass


class Setups(_Collection):
    def createInput(self, operationType):
        _need(operationType, int, "Setups_createInput", 2)
        return _new(SetupInput, _kind=operationType)

    def add(self, input):
        _need(input, SetupInput, "Setups_add", 2)
        setup = _entity(Setup, _name="Setup%d" % (len(self._items) + 1), _kind=input._kind, _cam=self._cam)
        setup._operations = _new(Operations, _items=[], _setup=setup)
        self._items.append(setup)
        return setup


_pending = []  # the toolpath computations under way, advanced by adsk.doEvents()


class GenerateToolpathFuture(Base):
    def _get_isGenerationCompleted(self):
        return self._turns <= 0

    def _get_numberOfOperations(self):
        return len(self._operations)

    def _turn(self):
        self._turns -= 1
        if self._turns == 0:
            for operation in self._operations:
                if operation._strategy == "broken":
                    operation._toolpath, operation._error = None, "No passes to link."
                else:
                    operation._toolpath, operation._error = "valid", ""


GenerateToolpathFuture.isGenerationCompleted = property(GenerateToolpathFuture._get_isGenerationCompleted)
GenerateToolpathFuture.numberOfOperations = property(GenerateToolpathFuture._get_numberOfOperations)


def _do_events():
    for future in list(_pending):
        future._turn()
        if future._turns <= 0:
            _pending.remove(future)


class MachiningTime(Base):
    pass


MachiningTime.machiningTime = property(lambda self: self._seconds)
MachiningTime.feedDistance = property(lambda self: self._feed)
MachiningTime.rapidDistance = property(lambda self: self._rapid)
MachiningTime.toolChangeCount = property(lambda self: 0)


class PostConfiguration(Base):
    pass


PostConfiguration.vendor = property(lambda self: self._vendor)
PostConfiguration.description = property(lambda self: self._description)
PostConfiguration.extension = property(lambda self: self._extension)
PostConfiguration.version = property(lambda self: "44253")


class PostConfigurationQuery(Base):
    def execute(self):
        return ObjectVector(_POSTS if self._location == LibraryLocations.Fusion360LibraryLocation else [])


class PostLibrary(Base):
    def createQuery(self, location):
        _need(location, int, "PostLibrary_createQuery", 2)
        if location == LibraryLocations.CloudLibraryLocation:
            raise RuntimeError("3 : Given url does not exist. Ensure a valid url.")
        return _new(PostConfigurationQuery, _location=location)


class CAMLibraryManager(Base):
    pass


CAMLibraryManager.postLibrary = property(lambda self: _new(PostLibrary))


class CAMManager(Base):
    @staticmethod
    def get():
        return _new(CAMManager)


CAMManager.libraryManager = property(lambda self: _new(CAMLibraryManager))

_POSTS = [
    _new(PostConfiguration, _vendor="Fanuc", _description="FANUC", _extension=".nc"),
    _new(PostConfiguration, _vendor="Fanuc", _description="FANUC Turning", _extension=".nc"),
    _new(PostConfiguration, _vendor="grbl", _description="Grbl", _extension=".nc"),
    _new(PostConfiguration, _vendor="Autodesk", _description="RS-274D", _extension=".nc"),
]


class NCProgramPostProcessOptions(Base):
    @staticmethod
    def create():
        return _new(NCProgramPostProcessOptions)


class NCProgramInput(Base):
    def _get_parameters(self):
        return self._parameters

    def _get_operations(self):
        return self._operations

    def _set_operations(self, value):
        self._operations = list(value)

    def _get_displayName(self):
        return self._name

    def _set_displayName(self, value):
        self._name = value


NCProgramInput.parameters = property(NCProgramInput._get_parameters)
NCProgramInput.operations = property(NCProgramInput._get_operations, NCProgramInput._set_operations)
NCProgramInput.displayName = property(NCProgramInput._get_displayName, NCProgramInput._set_displayName)


class NCProgram(Base):
    def postProcess(self, options=None):
        if self._post is None:
            raise RuntimeError("3 : the NC program has no post configuration")
        read = lambda name: self._parameters.itemByName(name).value.value  # noqa: E731
        if read("nc_program_openInEditor"):
            raise RuntimeError("the fake has no editor to open")
        folder = read("nc_program_output_folder")
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, read("nc_program_filename") + self._post._extension), "w") as out:
            out.write("%\nO" + str(read("nc_program_name")) + "\n(" + self._post._description + ")\nM30\n%\n")
        return True

    def _get_name(self):
        return self._name

    def _get_parameters(self):
        return self._parameters

    def _get_postConfiguration(self):
        return self._post

    def _set_postConfiguration(self, value):
        _need(value, PostConfiguration, "NCProgram_postConfiguration_set", 2)
        self._post = value


NCProgram.name = property(NCProgram._get_name)
NCProgram.parameters = property(NCProgram._get_parameters)
NCProgram.postConfiguration = property(NCProgram._get_postConfiguration, NCProgram._set_postConfiguration)


class NCPrograms(_Collection):
    def createInput(self):
        return _new(NCProgramInput, _name="NCProgram", _operations=[], _parameters=_parameters(
            nc_program_name="1001", nc_program_filename="1001", nc_program_output_folder="",
            nc_program_openInEditor=True))

    def add(self, input):
        _need(input, NCProgramInput, "NCPrograms_add", 2)
        program = _entity(NCProgram, _name=input._name, _parameters=input._parameters, _operations=input._operations,
                          _post=None)
        self._items.append(program)
        return program


class CAM(Base):
    def generateToolpath(self, operations):
        found = []
        for target in getattr(operations, "_items", None) or [operations]:  # one, or an ObjectCollection
            found.extend(target._operations._items if isinstance(target, Setup) else [target])
        return self._start(found)

    def generateAllToolpaths(self, skipValid):
        _need(skipValid, bool, "CAM_generateAllToolpaths", 2)
        found = [operation for setup in self._setups._items for operation in setup._operations._items]
        return self._start([operation for operation in found if not (skipValid and operation._toolpath == "valid")])

    def _start(self, operations):
        future = _new(GenerateToolpathFuture, _operations=operations, _turns=3 if operations else 0)
        if operations:
            _pending.append(future)
        return future

    def getMachiningTime(self, operations, feedScale, rapidFeed, toolChangeTime):
        return _new(MachiningTime, _seconds=6.8, _feed=11.1, _rapid=2.1)

    def _get_setups(self):
        return self._setups

    def _get_allOperations(self):
        return _new(_Collection, _items=[op for setup in self._setups._items for op in setup._operations._items])

    def _get_ncPrograms(self):
        return self._programs

    def _get_productType(self):
        return "CAMProductType"


CAM.setups = property(CAM._get_setups)
CAM.allOperations = property(CAM._get_allOperations)
CAM.ncPrograms = property(CAM._get_ncPrograms)
CAM.productType = property(CAM._get_productType)
CAM.cast = lambda arg: arg if isinstance(arg, CAM) else None


def new_cam():
    """Empty manufacturing data, as a document gets when the Manufacture workspace first opens."""
    cam = _entity(CAM)
    cam._setups = _new(Setups, _items=[], _cam=cam)
    cam._programs = _new(NCPrograms, _items=[])
    return cam
