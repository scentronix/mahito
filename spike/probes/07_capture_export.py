# Probes: viewport capture right after an edit, .f3d archive export timing, whether the API hands
# back the same underlying object for the same entity, and what entity tokens cost.
import os, time
out_dir = os.path.expanduser("~/.mahito/spike-out")
report = {}
design = adsk.fusion.Design.cast(app.activeProduct)
root = design.rootComponent

# Viewport capture immediately after a synchronous edit, with no event-loop turn in between.
run = app.executeTextCommand("Commands.Start " + CMD_ID)
vp = app.activeViewport
t = time.time()
vp.fit()
ok = vp.saveAsImageFile(os.path.join(out_dir, "after_edit.png"), 960, 720)
report["capture"] = {"ok": ok, "ms": round((time.time() - t) * 1000),
                     "bytes": os.path.getsize(os.path.join(out_dir, "after_edit.png")) if ok else 0,
                     "viewport_px": [vp.width, vp.height]}

# Archive export (the planned snapshot mechanism).
t = time.time()
em = design.exportManager
opts = em.createFusionArchiveExportOptions(os.path.join(out_dir, "snap.f3d"))
ok = em.execute(opts)
report["f3d_export"] = {"ok": ok, "ms": round((time.time() - t) * 1000),
                        "bytes": os.path.getsize(os.path.join(out_dir, "snap.f3d")) if ok else 0}

# Identity: two fetches of the same body.
a = root.bRepBodies.item(0)
b = root.bRepBodies.item(0)
ident = {"py_same": a is b, "eq": a == b}
try:
    ident["this_a"] = int(a.this); ident["this_b"] = int(b.this)
except BaseException as e:
    ident["this_err"] = repr(e)
try:
    da, db = a.__deref__(), b.__deref__()
    ident["deref_a"] = int(da.this); ident["deref_b"] = int(db.this)
    ident["deref_same"] = int(da.this) == int(db.this)
except BaseException as e:
    ident["deref_err"] = repr(e)
t = time.perf_counter()
for i in range(1000):
    tok = a.entityToken
ident["entityToken_us"] = round((time.perf_counter() - t) / 1000 * 1e6, 2)
ident["token_len"] = len(tok)
ident["tokens_equal"] = a.entityToken == b.entityToken
report["identity"] = ident
result = report
