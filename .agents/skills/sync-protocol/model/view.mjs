export const title = "Lumenfin Multi-Device Cloud Sync";

const devLabel = (d) => (d === "desktop" ? "Desktop" : "iOS");

const findActor = (from, to, pred) => {
  for (const d of ["desktop", "ios"]) {
    if (pred(d, from, to)) return d;
  }
  return null;
};

export const state = (v) => {
  const parts = [`Server seq ${v.serverCursor}`];
  if (v.progRow.present) {
    parts.push(
      v.progRow.removed
        ? `prog tombstoned (ts ${v.progRow.ts}, seq ${v.progRow.seq})`
        : `prog ts ${v.progRow.ts} (seq ${v.progRow.seq})`,
    );
  }
  if (v.libRow.present) {
    parts.push(`lib seq ${v.libRow.seq}`);
  }
  if (v.listRow.present) {
    parts.push(`list ts ${v.listRow.ts} (seq ${v.listRow.seq})`);
  }
  parts.push(`Desktop cur ${v.devCursor.desktop}, iOS cur ${v.devCursor.ios}`);
  const busy = [];
  for (const d of ["desktop", "ios"]) {
    if (v.pushInFlight[d]) {
      busy.push(
        `${devLabel(d)} push resp (${v.pushRespApplied[d] ? "applied" : "stale"}, cur ${v.pushRespCursor[d]})`,
      );
    }
    if (v.pullInFlight[d]) {
      busy.push(`${devLabel(d)} pull resp (cur ${v.pullRespCursor[d]})`);
    }
    if (v.clearState[d] === "waiting_server") {
      busy.push(`${devLabel(d)} clearing (req in flight)`);
    } else if (v.clearState[d] === "waiting_client") {
      busy.push(`${devLabel(d)} clearing (resp seq ${v.clearSeq[d]})`);
    }
  }
  if (busy.length > 0) parts.push(busy.join("; "));
  if (v.pushAdvancedCursor) parts.push("push advanced cursor");
  if (v.clearedPostClearProgress) parts.push("clear wiped post-clear progress");
  if (v.devCursor.desktop < v.devMaxCursor.desktop) parts.push("Desktop cursor regressed");
  if (v.devCursor.ios < v.devMaxCursor.ios) parts.push("iOS cursor regressed");
  if (v.progRow.present && v.progRow.ts < v.maxAcceptedProgTs) parts.push("stale LWW overwrite");
  if (v.listRow.present && v.listRow.ts < v.maxAcceptedListTs) parts.push("stale list LWW overwrite");
  return parts.join(" | ");
};

export const step = (action, from, to) => {
  if (action === "ExecuteUpsertProgress") {
    const d = findActor(from, to, (k, a, b) => !a.pushInFlight[k] && b.pushInFlight[k]);
    if (!d) return "server runs progress upsert";
    return to.pushRespApplied[d]
      ? `${devLabel(d)} upserts progress atomically (seq ${to.pushRespCursor[d]})`
      : `${devLabel(d)} progress push rejected as stale (cur ${to.pushRespCursor[d]})`;
  }
  if (action === "DeliverUpsertProgressResp") {
    const d = findActor(from, to, (k, a, b) => a.pushInFlight[k] && !b.pushInFlight[k]);
    return d ? `${devLabel(d)} applies push response (cur ${to.devCursor[d]})` : "device applies push response";
  }
  if (action === "PushLibrary") {
    const d = findActor(from, to, (k, a, b) => b.devSeenLibSeq[k] > a.devSeenLibSeq[k]);
    return d ? `${devLabel(d)} pushes library item (seq ${to.serverCursor})` : `device pushes library item (seq ${to.serverCursor})`;
  }
  if (action === "PushList") {
    const d = findActor(from, to, (k, a, b) => b.devSeenListSeq[k] > a.devSeenListSeq[k]);
    if (to.serverCursor === from.serverCursor) {
      return "stale list push rejected";
    }
    return d ? `${devLabel(d)} pushes list/item (ts ${to.listRow.ts}, seq ${to.serverCursor})` : `device pushes list/item (seq ${to.serverCursor})`;
  }
  if (action === "ExecutePull") {
    const d = findActor(from, to, (k, a, b) => !a.pullInFlight[k] && b.pullInFlight[k]);
    return d ? `${devLabel(d)} pulls delta atomically (cur ${to.pullRespCursor[d]})` : "device pulls delta";
  }
  if (action === "DeliverPullResp") {
    const d = findActor(from, to, (k, a, b) => a.pullInFlight[k] && !b.pullInFlight[k]);
    return d ? `${devLabel(d)} applies pull response (cur ${to.devCursor[d]})` : "device applies pull response";
  }
  if (action === "StartClearCloudHistory") {
    const d = findActor(from, to, (k, a, b) => a.clearState[k] === "idle" && b.clearState[k] === "waiting_server");
    return d ? `${devLabel(d)} starts clear cloud history (gen ${to.devGen[d]})` : "device starts clear history";
  }
  if (action === "ServerExecClearCloudHistory") {
    const d = findActor(from, to, (k, a, b) => a.clearState[k] === "waiting_server" && b.clearState[k] === "waiting_client");
    return d ? `server clears history for ${devLabel(d)} (seq ${to.clearSeq[d]})` : "server clears history";
  }
  if (action === "FinishClearCloudHistory") {
    const d = findActor(from, to, (k, a, b) => a.clearState[k] === "waiting_client" && b.clearState[k] === "idle");
    return d ? `${devLabel(d)} finishes clear cloud history` : "device finishes clear history";
  }
  if (action === "Done") return "bound reached";
  return action;
};
