"""Fake `adsk.core`. See the package docstring."""


def _new(cls, **fields):
    obj = object.__new__(cls)
    obj.__dict__.update(fields)
    obj.__dict__.setdefault("_valid", True)
    return obj


def _need(value, kind, method, position):
    """SWIG refuses arguments of the wrong type; so do we."""
    if kind is int and isinstance(value, bool) or not isinstance(value, kind):
        name = kind.__name__ if isinstance(kind, type) else "number"
        raise TypeError(f"in method '{method}', argument {position} of type '{name}'")


class Base(object):
    def __init__(self, *args, **kwargs):
        raise AttributeError("No constructor defined")

    def __eq__(self, rhs):
        return isinstance(rhs, Base) and self.__dict__.get("_id", id(self)) == rhs.__dict__.get("_id", id(rhs))

    def __hash__(self):
        return hash(self.__dict__.get("_id", id(self)))

    @staticmethod
    def classType():
        return "adsk::core::Base"

    def _get_objectType(self):
        return "adsk::" + type(self).__module__.split(".")[-1] + "::" + type(self).__name__

    def _get_isValid(self):
        return self._valid


class ObjectVector(object):
    """What Fusion returns where it has no collection class (`allJoints`, a query's results): a
    SWIG vector, with `len()` and indexing and nothing of the API's own."""

    def __init__(self, items=()):
        self._items = list(items)

    def __len__(self):
        return len(self._items)

    def __getitem__(self, index):
        return self._items[index]

    def __iter__(self):
        return iter(self._items)


Base.objectType = property(Base._get_objectType, doc="Returns a string indicating the type of the object.")
Base.isValid = property(Base._get_isValid, doc="Indicates if this object is still valid.")
Base.cast = lambda arg: arg if isinstance(arg, Base) else None


class DocumentTypes(object):
    FusionDesignDocumentType = 0
    DrawingDocumentType = 1


class Point3D(Base):
    @staticmethod
    def create(x=0.0, y=0.0, z=0.0):
        for position, value in enumerate((x, y, z), 1):
            _need(value, (int, float), "Point3D_create", position)
        return _new(Point3D, _x=float(x), _y=float(y), _z=float(z))

    def distanceTo(self, point):
        _need(point, Point3D, "Point3D_distanceTo", 2)
        return ((self._x - point._x) ** 2 + (self._y - point._y) ** 2 + (self._z - point._z) ** 2) ** 0.5

    def asArray(self):
        return [self._x, self._y, self._z]

    def getData(self):
        return (True, self._x, self._y, self._z)

    def _get_x(self):
        return self._x

    def _set_x(self, value):
        _need(value, (int, float), "Point3D__set_x", 2)
        self._x = float(value)

    def _get_y(self):
        return self._y

    def _get_z(self):
        return self._z


Point3D.x = property(Point3D._get_x, Point3D._set_x, doc="Gets and sets the X coordinate of the point.")
Point3D.y = property(Point3D._get_y, doc="Gets the Y coordinate of the point.")
Point3D.z = property(Point3D._get_z, doc="Gets the Z coordinate of the point.")
Point3D.cast = lambda arg: arg if isinstance(arg, Point3D) else None


class ValueInput(Base):
    @staticmethod
    def createByReal(realValue):
        _need(realValue, (int, float), "ValueInput_createByReal", 1)
        return _new(ValueInput, _real=float(realValue), _text=None)

    @staticmethod
    def createByString(stringValue):
        _need(stringValue, str, "ValueInput_createByString", 1)
        return _new(ValueInput, _real=None, _text=stringValue)

    def _get_realValue(self):
        return self._real

    def _get_stringValue(self):
        return self._text


ValueInput.realValue = property(ValueInput._get_realValue)
ValueInput.stringValue = property(ValueInput._get_stringValue)


class ObjectCollection(Base):
    @staticmethod
    def create():
        return _new(ObjectCollection, _items=[])

    def add(self, item):
        _need(item, Base, "ObjectCollection_add", 2)
        self._items.append(item)
        return True

    def item(self, index):
        _need(index, int, "ObjectCollection_item", 2)
        return self._items[index] if 0 <= index < len(self._items) else None

    def _get_count(self):
        return len(self._items)


ObjectCollection.count = property(ObjectCollection._get_count)


class Event(Base):
    def add(self, handler):
        self.__dict__.setdefault("_handlers", []).append(handler)
        return True

    def remove(self, handler):
        handlers = self.__dict__.setdefault("_handlers", [])
        if handler in handlers:
            handlers.remove(handler)
        return True


class DocumentEvent(Event):
    pass


class DataFile(Base):
    def deleteMe(self):
        self._valid = False
        return True

    def _get_name(self):
        return self._name

    def _set_name(self, value):
        self._name = value

    def _get_id(self):
        return self._file_id


DataFile.name = property(DataFile._get_name, DataFile._set_name)
DataFile.id = property(DataFile._get_id)


class Products(Base):
    def itemByProductType(self, productType):
        _need(productType, str, "Products_itemByProductType", 2)
        if productType == "DesignProductType" and self._document._design is not None:
            return self._document._design
        # The CAM data hangs off the design so that a rolled-back command takes it along.
        if productType == "CAMProductType" and getattr(self._document._design, "_cam", None) is not None:
            return self._document._design._cam
        raise RuntimeError("3 : failed to find product")


class Document(Base):
    def save(self, description):
        self._saves.append(description)
        return True

    def close(self, saveChanges):
        self._valid = False
        self._app._documents.remove(self)
        if self._app._active is self:
            self._app._active = self._app._documents[-1] if self._app._documents else None
        return True

    def activate(self):
        self._app._active = self
        return True

    def _get_name(self):
        return self._name

    def _get_dataFile(self):
        return self._data_file

    def _get_isModified(self):
        return self._modified

    def _get_isSaved(self):
        return False

    def _get_isActive(self):
        return self._app._active is self

    def _get_products(self):
        return _new(Products, _document=self)

    def __deepcopy__(self, memo):
        return self  # a document is never part of a design's undo snapshot


Document.name = property(Document._get_name)
Document.dataFile = property(Document._get_dataFile)
Document.isModified = property(Document._get_isModified)
Document.isSaved = property(Document._get_isSaved)
Document.isActive = property(Document._get_isActive)
Document.products = property(Document._get_products)


class Documents(Base):
    def add(self, documentType):
        _need(documentType, int, "Documents_add", 2)
        return self._app._open(self._app._new_design(), "Untitled")

    def item(self, index):
        items = self._app._documents
        return items[index] if 0 <= index < len(items) else None

    def _get_count(self):
        return len(self._app._documents)

    def __iter__(self):
        return iter(list(self._app._documents))


Documents.count = property(Documents._get_count)


class GeneralPreferences(Base):
    def _get_userLanguage(self):
        return self._language

    def _set_userLanguage(self, value):
        self._language = value


GeneralPreferences.userLanguage = property(GeneralPreferences._get_userLanguage, GeneralPreferences._set_userLanguage)


class Preferences(Base):
    def _get_generalPreferences(self):
        return self._general


Preferences.generalPreferences = property(Preferences._get_generalPreferences)


class HttpRequest(Base):
    @staticmethod
    def create(url, method):
        return _new(HttpRequest, _url=url, _method=method)


class FusionArchiveImportOptions(Base):
    pass


class ImportManager(Base):
    def createFusionArchiveImportOptions(self, fullFilename):
        _need(fullFilename, str, "ImportManager_createFusionArchiveImportOptions", 2)
        return _new(FusionArchiveImportOptions, _filename=fullFilename)

    def importToNewDocument(self, importOptions):
        import pickle

        _need(importOptions, FusionArchiveImportOptions, "ImportManager_importToNewDocument", 2)
        with open(importOptions._filename, "rb") as source:
            return self._app._open(pickle.load(source), "Untitled")


class ViewOrientations(object):
    IsoTopRightViewOrientation = 0
    FrontViewOrientation = 3
    BackViewOrientation = 4
    LeftViewOrientation = 5
    RightViewOrientation = 6
    TopViewOrientation = 10
    BottomViewOrientation = 11


class Camera(Base):
    def _get_viewOrientation(self):
        return self._orientation

    def _set_viewOrientation(self, value):
        _need(value, int, "Camera__set_viewOrientation", 2)
        self._orientation = value

    def _get_isFitView(self):
        return self._fit

    def _set_isFitView(self, value):
        self._fit = value

    def _get_isSmoothTransition(self):
        return self._smooth

    def _set_isSmoothTransition(self, value):
        self._smooth = value


Camera.viewOrientation = property(Camera._get_viewOrientation, Camera._set_viewOrientation)
Camera.isFitView = property(Camera._get_isFitView, Camera._set_isFitView)
Camera.isSmoothTransition = property(Camera._get_isSmoothTransition, Camera._set_isSmoothTransition)


class Viewport(Base):
    def saveAsImageFile(self, filename, width, height):
        _need(filename, str, "Viewport_saveAsImageFile", 2)
        _need(width, int, "Viewport_saveAsImageFile", 3)
        _need(height, int, "Viewport_saveAsImageFile", 4)
        with open(filename, "wb") as out:
            out.write(b"\x89PNG fake %dx%d view %d" % (width, height, self._orientation))
        return True

    def fit(self):
        return True

    def refresh(self):
        return True

    def _get_camera(self):
        # As in Fusion: a copy. Changing it does nothing until it is assigned back.
        return _new(Camera, _orientation=self._orientation, _fit=False, _smooth=True)

    def _set_camera(self, value):
        _need(value, Camera, "Viewport__set_camera", 2)
        self._orientation = value._orientation


Viewport.camera = property(Viewport._get_camera, Viewport._set_camera)


class CustomEventHandler(object):
    def __init__(self):
        pass


class CommandCreatedEventHandler(object):
    def __init__(self):
        pass


class CommandEventHandler(object):
    def __init__(self):
        pass


class CustomEvent(Event):
    pass


class CommandEvent(Event):
    pass


class Command(Base):
    def _get_execute(self):
        return self._execute


Command.execute = property(Command._get_execute)


class CommandDefinition(Base):
    def deleteMe(self):
        self._valid = False
        self._owner._items.remove(self)
        return True

    def _get_commandCreated(self):
        return self._created


CommandDefinition.commandCreated = property(CommandDefinition._get_commandCreated)


class CommandDefinitions(Base):
    def itemById(self, id):
        return next((item for item in self._items if item._id == id), None)

    def addButtonDefinition(self, id, name, tooltip, resourceFolder=""):
        definition = _new(CommandDefinition, _id=id, _owner=self, _created=_new(CommandEvent, _handlers=[]))
        self._items.append(definition)
        return definition


class Workspace(Base):
    def activate(self):
        self._ui._workspace = self._id
        document = self._ui._app._active
        if self._id == "CAMEnvironment" and document is not None and getattr(document._design, "_cam", None) is None:
            from . import cam

            document._design._cam = cam.new_cam()  # opening Manufacture is what creates the CAM data
        return True

    def _get_id(self):
        return self._id

    def _get_name(self):
        return {"CAMEnvironment": "Manufacture"}.get(self._id, "Design")


Workspace.id = property(Workspace._get_id)
Workspace.name = property(Workspace._get_name)


class Workspaces(Base):
    def itemById(self, id):
        _need(id, str, "Workspaces_itemById", 2)
        return _new(Workspace, _id=id, _ui=self._ui) if id in ("FusionSolidEnvironment", "CAMEnvironment") else None


class UserInterface(Base):
    def messageBox(self, text, title="", buttons=0, icon=0):
        self._boxes.append(text)
        return 0

    def _get_activeSelections(self):
        return ObjectCollection.create()

    def _get_commandDefinitions(self):
        return self._definitions

    def _get_activeCommand(self):
        return self._active_command

    def _get_activeWorkspace(self):
        if self._app._active is None:
            raise RuntimeError("2 : InternalValidationError : pCurrentSession")  # as Fusion does with nothing open
        return _new(Workspace, _id=self._workspace, _ui=self)

    def _get_workspaces(self):
        return _new(Workspaces, _ui=self)


UserInterface.activeSelections = property(UserInterface._get_activeSelections)
UserInterface.commandDefinitions = property(UserInterface._get_commandDefinitions)
UserInterface.activeCommand = property(UserInterface._get_activeCommand)
UserInterface.activeWorkspace = property(UserInterface._get_activeWorkspace)
UserInterface.workspaces = property(UserInterface._get_workspaces)


class _Args(object):
    pass


class Application(Base):
    """The fake's Fusion. Its "main thread" is whoever calls `_pump`: events fired from other
    threads wait in a queue until then, as Fusion delivers custom events on its main thread."""

    _instance = None

    @staticmethod
    def get():
        return Application._instance

    def _open(self, design, name):
        global _documents_made
        _documents_made += 1
        document = _new(Document, _id=("doc", _documents_made), _name=name, _saves=[], _modified=False, _app=self,
                        _design=design, _undo=[],
                        _data_file=_new(DataFile, _id=("file", _documents_made), _name=name, _file_id="urn:fake:1"))
        self._documents.append(document)
        self._active = document
        return document

    def _pump(self, timeout=0.05):
        """Delivers the events fired so far. Returns how many."""
        import queue

        delivered = 0
        while True:
            try:
                event_id = self._fired.get(timeout=timeout if delivered == 0 else 0)
            except queue.Empty:
                return delivered
            event = self._events.get(event_id)
            for handler in list(event._handlers) if event else ():
                handler.notify(_Args())
            delivered += 1

    def registerCustomEvent(self, eventId):
        _need(eventId, str, "Application_registerCustomEvent", 2)
        event = _new(CustomEvent, _handlers=[])
        self._events[eventId] = event
        return event

    def unregisterCustomEvent(self, eventId):
        return self._events.pop(eventId, None) is not None

    def fireCustomEvent(self, eventId, additionalInfo=""):
        if eventId not in self._events:
            raise RuntimeError("3 : the event is not registered")
        self._fired.put(eventId)
        return True

    def executeTextCommand(self, command):
        import copy

        self._text_commands.append(command)
        if not command.startswith("Commands.Start "):
            return "Ok"
        command_id = command.split(" ", 1)[1]
        document = self._active
        if command_id == "UndoCommand":
            if not document._undo:
                raise RuntimeError("3 : nothing to undo")
            document._design = document._undo.pop()
            return "Ok"
        definition = self._ui._definitions.itemById(command_id)
        if definition is None:
            raise RuntimeError("3 : there is no command " + command_id)
        before = copy.deepcopy(document._design) if document is not None else None
        running = _new(Command, _execute=_new(CommandEvent, _handlers=[]))
        created = _Args()
        created.command = running
        for handler in list(definition._created._handlers):
            handler.notify(created)
        args = _Args()
        args.executeFailed = False
        args.executeFailedMessage = ""
        self._ui._active_command = command_id
        try:
            for handler in list(running._execute._handlers):
                handler.notify(args)
        finally:
            self._ui._active_command = "SelectCommand"
        if document is not None and document._valid:
            if args.executeFailed:
                # A failed command leaves the design as it was. Objects the caller still holds
                # belong to the discarded state, as stale references do in Fusion.
                document._design = before
                raise RuntimeError("3 : " + args.executeFailedMessage)
            document._undo.append(before)
        return "Ok"

    def log(self, message, level=0, type=0):
        self._log.append(message)

    def _get_version(self):
        return "2707.1.38-fake"

    def _get_activeProduct(self):
        return self._active._design if self._active is not None else None

    def _get_activeDocument(self):
        return self._active

    def _get_documents(self):
        return _new(Documents, _app=self)

    def _get_activeViewport(self):
        return self._viewport

    def _get_importManager(self):
        return _new(ImportManager, _app=self)

    def _get_userInterface(self):
        return self._ui

    def _get_preferences(self):
        return self._preferences

    def _get_documentOpened(self):
        return _new(DocumentEvent, _handlers=[])


Application.version = property(Application._get_version)
Application.activeProduct = property(Application._get_activeProduct)
Application.activeDocument = property(Application._get_activeDocument)
Application.documents = property(Application._get_documents)
Application.activeViewport = property(Application._get_activeViewport)
Application.importManager = property(Application._get_importManager)
Application.userInterface = property(Application._get_userInterface)
Application.preferences = property(Application._get_preferences)
Application.documentOpened = property(Application._get_documentOpened)

_documents_made = 0


def _new_application():
    import queue

    app = _new(
        Application,
        _documents=[],
        _active=None,
        _viewport=_new(Viewport, _orientation=0),
        _ui=_new(UserInterface, _boxes=[], _definitions=_new(CommandDefinitions, _items=[]), _active_command="SelectCommand",
                 _workspace="FusionSolidEnvironment"),
        _preferences=_new(Preferences, _general=_new(GeneralPreferences, _language=0)),
        _text_commands=[],
        _events={},
        _fired=queue.Queue(),
        _log=[],
    )
    app._ui._app = app
    Application._instance = app
    return app


def Application_get():
    """SWIG also emits module-level copies of static methods. Scripts must not reach these."""
    return Application.get()
