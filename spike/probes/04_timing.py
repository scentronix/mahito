# Re-define the probe command with timestamps at each stage, to see where the latency sits.
import adsk.core, adsk.fusion, traceback, time
txn_handlers.clear()

class Exec2(adsk.core.CommandEventHandler):
    def notify(self, args):
        try:
            txn_state["t_exec_start"] = time.time()
            txn_state["events"].append("execute")
            root = adsk.fusion.Design.cast(app.activeProduct).rootComponent
            if txn_state.get("job") != "noop":
                make_box(root, 2)
                make_box(root, 3)
            txn_state["during"] = snapshot()
            if txn_state.get("job") == "fail":
                args.executeFailed = True
                args.executeFailedMessage = "mahito spike: failing on purpose"
            txn_state["t_exec_end"] = time.time()
        except BaseException:
            txn_state["error"] = traceback.format_exc()

class Destroy2(adsk.core.CommandEventHandler):
    def notify(self, args):
        txn_state["events"].append("destroy")
        txn_state["done"] = time.time()

class Created2(adsk.core.CommandCreatedEventHandler):
    def notify(self, args):
        try:
            txn_state["t_created"] = time.time()
            txn_state["events"].append("created")
            cmd = args.command
            e, d = Exec2(), Destroy2()
            cmd.execute.add(e)
            cmd.destroy.add(d)
            txn_handlers.extend([e, d])
        except BaseException:
            txn_state["error"] = traceback.format_exc()

old = ui.commandDefinitions.itemById(CMD_ID)
if old:
    old.deleteMe()
cmd_def = ui.commandDefinitions.addButtonDefinition(CMD_ID, "Mahito Spike Txn", "Mahito spike transaction probe")
created = Created2()
cmd_def.commandCreated.add(created)
txn_handlers.append(created)

def stages():
    t0 = txn_state.get("t0")
    out = {}
    for k in ("t_created", "t_exec_start", "t_exec_end", "done"):
        if txn_state.get(k):
            out[k] = round((txn_state[k] - t0) * 1000)
    return out
result = "redefined"
