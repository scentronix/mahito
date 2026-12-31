// Runs `job` with the closed groups of the timeline open. A closed one counts as a single step, also for
// where the marker is, and what is in it cannot be reached by its place. Fusion doesn't close them again
// when it takes a run back.
(job) => (params, S) => {
  let groups;
  try { groups = design.timeline.timelineGroups; } catch { /* There is no timeline, or it has no groups. */ }
  const closed = groups?.toArray().filter((group) => group.isCollapsed) ?? [];
  try {
    for (const group of closed) group.isCollapsed = false;
    return job(params, S);
  } finally {
    for (const group of closed) try { group.isCollapsed = true; } catch { /* What went wrong first is what is told. */ }
  }
}
