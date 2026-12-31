// The design as in the picture it was modelled after: the same direction, scale and place.
const [azimuth, elevation] = [deg(33.167), deg(19.821)], pixel = 1 / 1.08812 // mm
const [width, height] = [2000, 1306]
const x = (width / 2 - 942.94) * pixel / Math.cos(azimuth)
const drop = Math.sin(elevation) * Math.sin(azimuth) * x
const y = ((673.535 - height / 2) * pixel + drop) / Math.cos(elevation)
const camera = app.activeViewport.camera
camera.isSmoothTransition = false
camera.cameraType = adsk.core.CameraTypes.OrthographicCameraType
camera.target = point(mm(x), mm(y), 0)
camera.eye = point(
  mm(x + 2000 * Math.sin(azimuth) * Math.cos(elevation)),
  mm(y + 2000 * Math.sin(elevation)),
  mm(2000 * Math.cos(azimuth) * Math.cos(elevation)))
camera.upVector = vector(0, 1, 0)
camera.viewExtents = mm(height * pixel)
app.activeViewport.camera = camera
return app.activeViewport.saveAsImageFile(ma.params.out ?? "downhill-frame.png", width, height)
