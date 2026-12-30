import collections
import copy
import os
import threading


class Base:
    @staticmethod
    def classType():
        return "adsk::core::Base"

    @property
    def objectType(self):
        return type(self).__module__.replace(".", "::") + "::" + type(self).__name__

    @property
    def isValid(self):
        return True


class List(Base):
    """One of Fusion's collections, over whatever `read` returns."""

    def __init__(self, read):
        self._read = read

    @property
    def count(self) -> int:
        return len(self._read())

    def item(self, index: int):
        return self._read()[index]

    def itemByName(self, name: str):
        return next((item for item in self._read() if item.name == name), None)


class Point3D(Base):
    def __init__(self, x, y, z):
        self._at = (float(x), float(y), float(z))

    @staticmethod
    def create(x: float, y: float, z: float) -> "Point3D":
        """Creates a point."""
        return Point3D(x, y, z)

    x = property(lambda self: self._at[0])
    y = property(lambda self: self._at[1])
    z = property(lambda self: self._at[2])


# --- events and commands ------------------------------------------------------------------------


class EventHandler:
    pass


class CustomEventHandler(EventHandler):
    pass


class CommandCreatedEventHandler(EventHandler):
    pass


class CommandEventHandler(EventHandler):
    pass


class Event(Base):
    def __init__(self):
        self._handlers = []

    def add(self, handler):
        self._handlers.append(handler)
        return True

    def _fire(self, args):
        for handler in list(self._handlers):
            handler.notify(args)


class _Args:
    executeFailed = False
    executeFailedMessage = ""


class Command(Base):
    def __init__(self):
        self.execute = Event()


class CommandDefinition(Base):
    def __init__(self, definitions, id):
        self._definitions, self.id = definitions, id
        self.commandCreated = Event()

    def deleteMe(self):
        del self._definitions[self.id]


class CommandDefinitions(Base):
    def __init__(self):
        self._all = {}

    def itemById(self, id):
        return self._all.get(id)

    def addButtonDefinition(self, id, name, tooltip):
        self._all[id] = CommandDefinition(self._all, id)
        return self._all[id]


class UserInterface(Base):
    def __init__(self):
        self.activeCommand = "SelectCommand"
        self._definitions = CommandDefinitions()

    @property
    def commandDefinitions(self) -> CommandDefinitions:
        return self._definitions

    def messageBox(self, text: str):
        raise AssertionError("a message box would block Fusion")


# --- documents ----------------------------------------------------------------------------------


class DocumentTypes:
    FusionDesignDocumentType = 0


class Document(Base):
    def __init__(self, app, name):
        from . import fusion

        self._app, self._name = app, name
        self._open = True
        self.isSaved, self.isModified = False, False
        self.data = {"features": [], "parameters": {}}
        self._past, self._future = [], []
        self._design = fusion.Design(self)

    name = property(lambda self: self._name)
    isValid = property(lambda self: self._open)
    isActive = property(lambda self: self._app.activeDocument is self)
    products = property(lambda self: Products(self))

    def activate(self):
        self._app.activeDocument = self

    def close(self, saveChanges: bool):
        self._open = False
        self._app._documents.remove(self)
        self._app.activeDocument = self._app._documents[-1] if self._app._documents else None


class FusionDocument(Document):
    pass


class Products(Base):
    def __init__(self, document):
        self._document = document

    def itemByProductType(self, productType: str):
        if productType != "DesignProductType":
            raise RuntimeError("3 : object does not exist")
        return self._document._design


class Documents(List):
    def __init__(self, app):
        super().__init__(lambda: app._documents)
        self._app = app

    def add(self, documentType: int) -> Document:
        document = FusionDocument(self._app, "Untitled")
        self._app._documents.append(document)
        document.activate()
        return document


class Viewport(Base):
    def refresh(self):
        pass

    def saveAsImageFile(self, filename: str, width: int, height: int) -> bool:
        with open(filename, "wb") as out:
            out.write(b"\x89PNG fake")
        return True

    @property
    def camera(self):
        return Camera()

    @camera.setter
    def camera(self, value):
        self.seen = value


class Camera(Base):
    isSmoothTransition = property(lambda self: True, lambda self, value: None)
    isFitView = property(lambda self: True, lambda self, value: None)
    viewOrientation = property(lambda self: 0, lambda self, value: None)


class ViewOrientations:
    TopViewOrientation = 3
    IsoTopRightViewOrientation = 7


class ImportManager(Base):
    def __init__(self, app):
        self._app = app

    def createFusionArchiveImportOptions(self, filename: str) -> str:
        return filename

    def importToNewDocument(self, importOptions) -> Document:
        return self._app.documents.add(0) if os.path.isfile(importOptions) else None


class Application(Base):
    _one = None

    def __init__(self):
        self.version = "9.9.9"
        self._ui = UserInterface()
        self._viewport, self.activeDocument = Viewport(), None
        self._documents = []
        self._events = {}
        self._queue = collections.deque()
        self._lock = threading.Lock()
        self.turns = 0
        self.stuck = False
        self.notes = []

    @staticmethod
    def get() -> "Application":
        Application._one = Application._one or Application()
        return Application._one

    @property
    def userInterface(self) -> UserInterface:
        return self._ui

    @property
    def activeViewport(self) -> Viewport:
        return self._viewport

    @property
    def importManager(self) -> ImportManager:
        return ImportManager(self)

    @property
    def documents(self) -> Documents:
        return Documents(self)

    def registerCustomEvent(self, id: str):
        self._events[id] = Event()
        return self._events[id]

    def unregisterCustomEvent(self, id: str):
        if self._events.pop(id, None) is None:
            raise RuntimeError("2 : InternalValidationError : event")
        return True

    def fireCustomEvent(self, id: str, info: str) -> bool:
        with self._lock:
            self._queue.append(id)
        return True

    def _pump(self):
        """What Fusion's event loop does on the main thread."""
        while self._queue and not self.stuck:
            with self._lock:
                event = self._events.get(self._queue.popleft())
            if event is not None:
                event._fire(None)

    def executeTextCommand(self, command: str) -> str:
        document, name = self.activeDocument, command.removeprefix("Commands.Start ")
        if name in ("UndoCommand", "RedoCommand"):
            take, give = (document._past, document._future)[:: 1 if name == "UndoCommand" else -1]
            if not take:
                raise RuntimeError("3 : the command is not enabled")
            give.append(document.data)
            document.data = take.pop()
            return ""
        definition, before = self.userInterface.commandDefinitions.itemById(name), copy.deepcopy(document.data)
        created = _Args()
        created.command = Command()
        definition.commandCreated._fire(created)
        args = _Args()
        created.command.execute._fire(args)
        if args.executeFailed:
            document.data = before
            self.notes.append(args.executeFailedMessage)
            raise RuntimeError("3 : " + args.executeFailedMessage)
        if document.data != before:
            document._past.append(before)
            document._future.clear()
        return ""


class HttpRequest(Base):
    @staticmethod
    def create(url: str, method: int):
        return HttpRequest()
