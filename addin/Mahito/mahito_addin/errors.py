"""The one error type a command raises on purpose."""


class MahitoError(Exception):
    """A failure with a code the caller can act on. See `ma guide errors` for the codes."""

    def __init__(self, code, message, hint=None, retryable=False, details=None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.hint = hint
        self.retryable = retryable
        self.details = details

    def to_json(self):
        out = {"code": self.code, "message": self.message}
        if self.hint:
            out["hint"] = self.hint
        if self.retryable:
            out["retryable"] = True
        if self.details:
            out["details"] = self.details
        return out
