"""Sessions: names for the open documents commands work on.

The default session is whatever document is in front, so "do this in my design" works without
any setup. A named session is pinned to one document and stays on it when the person switches
to another, which is what an agent working alongside them needs.
"""

import time

from .errors import MahitoError

DEFAULT = "default"


class Sessions:
    def __init__(self, app):
        self.app = app
        self._pinned = {}

    def pin(self, name, document):
        if name == DEFAULT:
            raise MahitoError("BAD_PARAMS", "The default session always follows the document in front; give this one another name.")
        self._pinned[name] = {"document": document, "since": time.time()}

    def forget(self, name):
        if name not in self._pinned:
            raise MahitoError("BAD_PARAMS", f"There is no session {name!r}.", hint="`ma session list` shows them.")
        del self._pinned[name]

    def document(self, name):
        """The session's document, brought to the front if it is not there already."""
        name = name or DEFAULT
        if name == DEFAULT:
            document = self.app.activeDocument
            if document is None:
                raise MahitoError("NO_DOCUMENT", "No document is open in Fusion.",
                                  hint="Open one, or `ma session new <name>` for an empty design.")
            return document
        entry = self._pinned.get(name)
        if entry is None:
            raise MahitoError("NO_DOCUMENT", f"There is no session {name!r}.",
                              hint="`ma session new` or `ma session attach` makes one; `ma session list` shows them.")
        document = entry["document"]
        if not document.isValid:
            raise MahitoError("NO_DOCUMENT", f"Session {name!r} lost its document: it was closed.",
                              hint=f"`ma session attach {name}` binds it to an open document again.")
        if not document.isActive:
            document.activate()
        return document

    def listing(self):
        active = self.app.activeDocument
        out = [{"name": DEFAULT, "document": active.name if active else None, "follows": "the document in front"}]
        for name, entry in sorted(self._pinned.items()):
            document = entry["document"]
            valid = bool(document.isValid)
            out.append({
                "name": name,
                "document": document.name if valid else None,
                "open": valid,
                "in_front": bool(valid and document.isActive),
            })
        return out
