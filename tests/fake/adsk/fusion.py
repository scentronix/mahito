import os

from .core import Base, List


class DistanceUnits:
    MillimeterDistanceUnits = 0
    InchDistanceUnits = 3


class _Named(Base):
    """Something in the document's data, which an undo can take away."""

    def __init__(self, document, index):
        self._document, self._index = document, index

    @property
    def _data(self):
        try:
            return self._document.data["features"][self._index]
        except IndexError:
            raise RuntimeError("3 : object is invalid") from None

    @property
    def name(self) -> str:
        return self._data["name"]

    @name.setter
    def name(self, value):
        if not value:
            raise RuntimeError("3 : a name cannot be empty")
        self._data["name"] = value

    def __eq__(self, other):
        return isinstance(other, _Named) and self._index == other._index

    def __hash__(self):
        return self._index


class Sketch(_Named):
    @property
    def healthState(self) -> int:
        return self._data.get("health", 0)

    @property
    def errorOrWarningMessage(self) -> str:
        return "the profile is open" if self.healthState else ""

    def importSVG(self, fullFilename: str, x: float) -> bool:
        """Imports a file."""
        return os.path.exists(fullFilename)


class Sketches(List):
    def __init__(self, document):
        super().__init__(lambda: [Sketch(document, i) for i in range(len(document.data["features"]))])
        self._document = document

    def add(self, *args) -> Sketch:
        """Creates a sketch.
        planarEntity : The plane to draw on.
        occurrenceForCreation : Where it is made.
        Returns the new sketch."""
        if not args or not isinstance(args[0], str):
            raise TypeError("in method 'Sketches_add', argument 2 of type 'Base'")
        features = self._document.data["features"]
        features.append({"name": f"Sketch{len(features) + 1}", "health": int(args[0] == "warn")})
        return Sketch(self._document, len(features) - 1)


class Component(Base):
    def __init__(self, document):
        self._document = document

    name = property(lambda self: "(Unsaved)")
    sketches = property(lambda self: Sketches(self._document))

    @property
    def allJoints(self):
        return JointVector([1, 2])


class JointVector:
    """What Fusion returns where it has no collection: no `classType`, only a length and an index."""

    def __init__(self, items):
        self._items = items

    def __len__(self):
        return len(self._items)

    def __getitem__(self, index):
        return self._items[index]


class ExportOptions(Base):
    def __init__(self, filename):
        self.filename = filename


class ExportManager(Base):
    def createFusionArchiveExportOptions(self, *args) -> ExportOptions:
        """Creates the options of an archive.
        filename : The file to write.
        geometry : What to write."""
        return ExportOptions(args[0])

    def execute(self, exportOptions: ExportOptions) -> bool:
        with open(exportOptions.filename, "w", encoding="utf-8") as out:
            out.write("archive")
        return True


class FusionUnitsManager(Base):
    distanceDisplayUnits = DistanceUnits.MillimeterDistanceUnits


class Design(Base):
    def __init__(self, document):
        self._document = document
        self.fusionUnitsManager = FusionUnitsManager()

    designType = property(lambda self: 1)
    rootComponent = property(lambda self: Component(self._document))
    exportManager = property(lambda self: ExportManager())

    @property
    def allComponents(self):
        return List(lambda: [Component(self._document)])

    @property
    def timeline(self):
        return Component(self._document).sketches


Design.cast = lambda arg: arg if isinstance(arg, Design) else None
