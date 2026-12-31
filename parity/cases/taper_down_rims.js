// Which way the rims of tapered extrusions run that go down from their sketch, and of the same that go up.
;[["20 mm", "-10 deg"], ["20 mm", "10 deg"], ["-20 mm", "-10 deg"], ["-20 mm", "10 deg"]].forEach(([h, angle], n) => {
  const s = sketch(); circle(s, 10 * n, 0, 1 + n / 10)
  const l = root.features.extrudeFeatures, i = l.createInput(prof(s), NEW); i.setOneSideExtent(F.DistanceExtentDefinition.create(value(h)), F.ExtentDirections.PositiveExtentDirection, value(angle)); l.add(i)
})
return [root.bRepBodies.toArray().map((b) => b.edges.toArray().map((e) => [e.geometry.center.z, e.geometry.normal.z].map((v) => Math.round(v * 1e6) / 1e6 + 0)).sort((a, b) => b[0] - a[0])), measure()]
