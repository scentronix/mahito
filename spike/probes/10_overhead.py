# Probe: what one property read costs through the engine, against the raw API.
import time
body = app.activeProduct.rootComponent.bRepBodies.item(0)
t = time.perf_counter()
for _ in range(10000):
    body.name
raw_us = (time.perf_counter() - t) * 100
out = run_script('''
const body = root.bRepBodies.item(0)
let n = 0
for (let i = 0; i < 10000; i++) { if (body.name) n++ }
const faces = root.bRepBodies.item(0).faces
let area = 0
for (let round = 0; round < 200; round++) for (const face of faces) area += face.area
return { n, area: Math.round(area) }
''')
result = {"raw_us_per_read": round(raw_us, 2), "engine": out}
