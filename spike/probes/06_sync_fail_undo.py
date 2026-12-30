# Probe, all synchronous via "Commands.Start":
#  1. a failed execute: is the design restored by the time the call returns?
#  2. a successful execute followed by one undo: does one undo remove all four timeline items?
import time
def run_sync(job):
    txn_state.clear()
    txn_state.update({"job": job, "events": [], "before": snapshot(), "t0": time.time()})
    try:
        ret = app.executeTextCommand("Commands.Start " + CMD_ID)
    except RuntimeError as e:
        ret = "raised: " + str(e)
    return {"returned": ret, "events": list(txn_state["events"]), "before": txn_state["before"],
            "during": txn_state.get("during"), "after": snapshot(), "ms": round((time.time() - txn_state["t0"]) * 1000),
            "err": txn_state.get("error")}

report = {}
report["fail"] = run_sync("fail")
report["ok"] = run_sync("ok")
t = time.time()
try:
    report["undo_returned"] = app.executeTextCommand("Commands.Start UndoCommand")
except BaseException as e:
    report["undo_err"] = repr(e)
report["after_one_undo"] = snapshot()
report["undo_ms"] = round((time.time() - t) * 1000)
result = report
