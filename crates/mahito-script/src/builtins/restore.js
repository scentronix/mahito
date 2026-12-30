// Opens an archive as a new document, beside whatever is open.
({ file }, S) => {
  const manager = app.importManager;
  const opened = manager.importToNewDocument(manager.createFusionArchiveImportOptions(S("path", file)));
  return opened === null ? S("fail", "FUSION_ERROR", `Fusion could not open ${file}.`) : { document: opened.name };
}
