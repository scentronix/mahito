# Probe: does the text command "Commands.Start <id>" run our command synchronously, avoiding the
# one-to-two-second wait that CommandDefinition.execute() has from a custom event handler?
import time
txn_state.clear()
txn_state.update({"job": "ok", "events": [], "before": snapshot(), "t0": time.time()})
out = None
err = None
try:
    out = app.executeTextCommand("Commands.Start " + CMD_ID)
except BaseException as e:
    err = repr(e)
result = {"returned": out, "err": err, "events_on_return": list(txn_state["events"]), "stages": stages(),
          "after": snapshot(), "ms": round((time.time() - txn_state["t0"]) * 1000)}
