---------------------------- MODULE LumenfinSync ----------------------------
EXTENDS Integers, FiniteSets

CONSTANTS
    MaxSeq,
    MaxTs

ASSUME MaxSeq \in Nat /\ MaxSeq >= 2
ASSUME MaxTs \in Nat /\ MaxTs >= 2

Devices == {"desktop", "ios"}

Max(a, b) == IF a >= b THEN a ELSE b

VARIABLES
    serverCursor,
    progRow,
    libRow,
    listRow,
    maxAcceptedProgTs,
    maxAcceptedListTs,
    seenSeqs,
    duplicateSeqAllocated,
    pushAdvancedCursor,
    clearedPostClearProgress,
    devCursor,
    devSeenProgSeq,
    devSeenLibSeq,
    devSeenListSeq,
    devMaxCursor,
    devGen,
    devBusy,
    pushInFlight,
    pushGen,
    pushRespCursor,
    pushRespApplied,
    pushRespProgSeq,
    pullInFlight,
    pullGen,
    pullRespCursor,
    pullRespProgSeq,
    pullRespLibSeq,
    pullRespListSeq,
    clearState,
    clearGen,
    clearSeq

vars == <<
    serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
    seenSeqs, duplicateSeqAllocated,
    pushAdvancedCursor, clearedPostClearProgress,
    devCursor, devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devMaxCursor, devGen, devBusy,
    pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
    pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
    clearState, clearGen, clearSeq
>>

NoProgRow == [present |-> FALSE, ts |-> 0, seq |-> 0, removed |-> FALSE]
NoLibRow  == [present |-> FALSE, ts |-> 0, seq |-> 0]
NoListRow == [present |-> FALSE, ts |-> 0, seq |-> 0]

ClearStates == {"idle", "waiting_server", "waiting_client"}

TypeOK ==
    /\ serverCursor \in 0..MaxSeq
    /\ progRow \in [present: BOOLEAN, ts: 0..(MaxTs + MaxSeq), seq: 0..MaxSeq, removed: BOOLEAN]
    /\ libRow \in [present: BOOLEAN, ts: 0..MaxTs, seq: 0..MaxSeq]
    /\ listRow \in [present: BOOLEAN, ts: 0..MaxTs, seq: 0..MaxSeq]
    /\ maxAcceptedProgTs \in 0..(MaxTs + MaxSeq)
    /\ maxAcceptedListTs \in 0..MaxTs
    /\ seenSeqs \subseteq 1..MaxSeq
    /\ duplicateSeqAllocated \in BOOLEAN
    /\ pushAdvancedCursor \in BOOLEAN
    /\ clearedPostClearProgress \in BOOLEAN
    /\ devCursor \in [Devices -> 0..MaxSeq]
    /\ devSeenProgSeq \in [Devices -> 0..MaxSeq]
    /\ devSeenLibSeq \in [Devices -> 0..MaxSeq]
    /\ devSeenListSeq \in [Devices -> 0..MaxSeq]
    /\ devMaxCursor \in [Devices -> 0..MaxSeq]
    /\ devGen \in [Devices -> 0..1]
    /\ devBusy \in [Devices -> BOOLEAN]
    /\ pushInFlight \in [Devices -> BOOLEAN]
    /\ pushGen \in [Devices -> 0..1]
    /\ pushRespCursor \in [Devices -> 0..MaxSeq]
    /\ pushRespApplied \in [Devices -> BOOLEAN]
    /\ pushRespProgSeq \in [Devices -> 0..MaxSeq]
    /\ pullInFlight \in [Devices -> BOOLEAN]
    /\ pullGen \in [Devices -> 0..1]
    /\ pullRespCursor \in [Devices -> 0..MaxSeq]
    /\ pullRespProgSeq \in [Devices -> 0..MaxSeq]
    /\ pullRespLibSeq \in [Devices -> 0..MaxSeq]
    /\ pullRespListSeq \in [Devices -> 0..MaxSeq]
    /\ clearState \in [Devices -> ClearStates]
    /\ clearGen \in [Devices -> 0..1]
    /\ clearSeq \in [Devices -> 0..MaxSeq]

Init ==
    /\ serverCursor = 0
    /\ progRow = NoProgRow
    /\ libRow = NoLibRow
    /\ listRow = NoListRow
    /\ maxAcceptedProgTs = 0
    /\ maxAcceptedListTs = 0
    /\ seenSeqs = {}
    /\ duplicateSeqAllocated = FALSE
    /\ pushAdvancedCursor = FALSE
    /\ clearedPostClearProgress = FALSE
    /\ devCursor = [d \in Devices |-> 0]
    /\ devSeenProgSeq = [d \in Devices |-> 0]
    /\ devSeenLibSeq = [d \in Devices |-> 0]
    /\ devSeenListSeq = [d \in Devices |-> 0]
    /\ devMaxCursor = [d \in Devices |-> 0]
    /\ devGen = [d \in Devices |-> 0]
    /\ devBusy = [d \in Devices |-> FALSE]
    /\ pushInFlight = [d \in Devices |-> FALSE]
    /\ pushGen = [d \in Devices |-> 0]
    /\ pushRespCursor = [d \in Devices |-> 0]
    /\ pushRespApplied = [d \in Devices |-> FALSE]
    /\ pushRespProgSeq = [d \in Devices |-> 0]
    /\ pullInFlight = [d \in Devices |-> FALSE]
    /\ pullGen = [d \in Devices |-> 0]
    /\ pullRespCursor = [d \in Devices |-> 0]
    /\ pullRespProgSeq = [d \in Devices |-> 0]
    /\ pullRespLibSeq = [d \in Devices |-> 0]
    /\ pullRespListSeq = [d \in Devices |-> 0]
    /\ clearState = [d \in Devices |-> "idle"]
    /\ clearGen = [d \in Devices |-> 0]
    /\ clearSeq = [d \in Devices |-> 0]

(*
 * Client cursor update for push responses:
 * Neither Desktop (src/app/sync.rs: handle_sync_push) nor iOS
 * (ios/Lumenfin/Core/AppStore.swift: pushProgressRecordInBackground,
 * pushProgressBatchInBackground, pushLibraryRecordsInBackground) advances
 * its sync cursor from a push response. Only pulls advance devCursor.
 *)
NextCursorAfterPush(d, applied, respCursor) ==
    devCursor[d]

(*
 * Atomic D1SyncDatabase.upsertProgress via db.batch() (sync-server/src/db.ts).
 * May run concurrently with an in-flight pull on the same device.
 *)
ExecuteUpsertProgress(d, ts) ==
    /\ ~pushInFlight[d]
    /\ ts \in 1..MaxTs
    /\ IF progRow.present /\ ts < progRow.ts
       THEN /\ pushInFlight' = [pushInFlight EXCEPT ![d] = TRUE]
            /\ pushGen' = [pushGen EXCEPT ![d] = devGen[d]]
            /\ pushRespCursor' = [pushRespCursor EXCEPT ![d] = serverCursor]
            /\ pushRespApplied' = [pushRespApplied EXCEPT ![d] = FALSE]
            /\ pushRespProgSeq' = [pushRespProgSeq EXCEPT ![d] = progRow.seq]
            /\ UNCHANGED <<serverCursor, progRow, maxAcceptedProgTs,
                           seenSeqs, duplicateSeqAllocated>>
       ELSE /\ serverCursor < MaxSeq
            /\ LET nextSeq == serverCursor + 1
               IN /\ serverCursor' = nextSeq
                  /\ duplicateSeqAllocated' = (duplicateSeqAllocated \/ nextSeq \in seenSeqs)
                  /\ seenSeqs' = seenSeqs \cup {nextSeq}
                  /\ progRow' = [present |-> TRUE, ts |-> ts, seq |-> nextSeq, removed |-> FALSE]
                  /\ maxAcceptedProgTs' = Max(maxAcceptedProgTs, ts)
                  /\ pushInFlight' = [pushInFlight EXCEPT ![d] = TRUE]
                  /\ pushGen' = [pushGen EXCEPT ![d] = devGen[d]]
                  /\ pushRespCursor' = [pushRespCursor EXCEPT ![d] = nextSeq]
                  /\ pushRespApplied' = [pushRespApplied EXCEPT ![d] = TRUE]
                  /\ pushRespProgSeq' = [pushRespProgSeq EXCEPT ![d] = nextSeq]
    /\ UNCHANGED <<libRow, listRow, maxAcceptedListTs, pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devMaxCursor, devGen, devBusy,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Client processes PUT /v1/sync/progress response.
 * Drops stale generations and leaves devCursor unchanged.
 *)
DeliverUpsertProgressResp(d) ==
    /\ pushInFlight[d]
    /\ IF pushGen[d] /= devGen[d]
       THEN UNCHANGED <<pushAdvancedCursor, devCursor, devSeenProgSeq, devMaxCursor>>
       ELSE LET applied == pushRespApplied[d]
                respCur == pushRespCursor[d]
                nextCur == NextCursorAfterPush(d, applied, respCur)
            IN /\ devCursor' = [devCursor EXCEPT ![d] = nextCur]
               /\ devMaxCursor' = [devMaxCursor EXCEPT ![d] = Max(@, nextCur)]
               /\ pushAdvancedCursor' = (pushAdvancedCursor \/ nextCur /= devCursor[d])
               /\ devSeenProgSeq' =
                    IF applied \/ d = "ios"
                    THEN [devSeenProgSeq EXCEPT ![d] = Max(@, pushRespProgSeq[d])]
                    ELSE devSeenProgSeq
    /\ pushInFlight' = [pushInFlight EXCEPT ![d] = FALSE]
    /\ pushGen' = [pushGen EXCEPT ![d] = 0]
    /\ pushRespCursor' = [pushRespCursor EXCEPT ![d] = 0]
    /\ pushRespApplied' = [pushRespApplied EXCEPT ![d] = FALSE]
    /\ pushRespProgSeq' = [pushRespProgSeq EXCEPT ![d] = 0]
    /\ UNCHANGED <<serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
                   seenSeqs, duplicateSeqAllocated, clearedPostClearProgress,
                   devSeenLibSeq, devSeenListSeq, devGen, devBusy,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Atomic library write via POST /v1/sync/push -> D1SyncDatabase.#upsertLibrary
 * (sync-server/src/db.ts) using db.batch(). Neither client advances devCursor.
 *)
PushLibrary(d) ==
    /\ serverCursor < MaxSeq
    /\ ~libRow.present
    /\ LET nextSeq == serverCursor + 1
       IN /\ serverCursor' = nextSeq
          /\ duplicateSeqAllocated' = (duplicateSeqAllocated \/ nextSeq \in seenSeqs)
          /\ seenSeqs' = seenSeqs \cup {nextSeq}
          /\ libRow' = [present |-> TRUE, ts |-> 1, seq |-> nextSeq]
          /\ devSeenLibSeq' = [devSeenLibSeq EXCEPT ![d] = Max(@, nextSeq)]
    /\ UNCHANGED <<progRow, listRow, maxAcceptedProgTs, maxAcceptedListTs, pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenListSeq, devMaxCursor, devGen, devBusy,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Atomic list / list_item / release_notification write via POST /v1/sync/push ->
 * D1SyncDatabase.#upsertList / #upsertListItem / #upsertReleaseNotification
 * (sync-server/src/db.ts) using db.batch() with SQL-level LWW guard.
 * All three tables share the identical atomic 2-statement db.batch() LWW pattern
 * and clear-history preservation, so listRow/PushList models all three without
 * multiplying the TLC state space. Neither client advances devCursor.
 *)
PushList(d, ts) ==
    /\ ts \in 1..MaxTs
    /\ IF listRow.present /\ ts < listRow.ts
       THEN UNCHANGED <<serverCursor, listRow, maxAcceptedListTs,
                        seenSeqs, duplicateSeqAllocated, devSeenListSeq>>
       ELSE /\ serverCursor < MaxSeq
            /\ LET nextSeq == serverCursor + 1
               IN /\ serverCursor' = nextSeq
                  /\ duplicateSeqAllocated' = (duplicateSeqAllocated \/ nextSeq \in seenSeqs)
                  /\ seenSeqs' = seenSeqs \cup {nextSeq}
                  /\ listRow' = [present |-> TRUE, ts |-> ts, seq |-> nextSeq]
                  /\ maxAcceptedListTs' = Max(maxAcceptedListTs, ts)
                  /\ devSeenListSeq' = [devSeenListSeq EXCEPT ![d] = Max(@, nextSeq)]
    /\ UNCHANGED <<progRow, libRow, maxAcceptedProgTs,
                   pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenLibSeq, devMaxCursor, devGen, devBusy,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Atomic D1SyncDatabase.pullSince via db.batch() (sync-server/src/db.ts).
 * Reads accounts, progress, library, lists, list_items, and release_notifications
 * in one transaction.
 * Guarded by ~devBusy[d] on both Desktop (sync_busy) and iOS (isSyncing).
 *)
ExecutePull(d) ==
    /\ ~devBusy[d]
    /\ ~pullInFlight[d]
    /\ LET since == devCursor[d]
           pSeq  == IF progRow.present /\ progRow.seq > since THEN progRow.seq ELSE 0
           lSeq  == IF libRow.present /\ libRow.seq > since THEN libRow.seq ELSE 0
           liSeq == IF listRow.present /\ listRow.seq > since THEN listRow.seq ELSE 0
       IN /\ devBusy' = [devBusy EXCEPT ![d] = TRUE]
          /\ pullInFlight' = [pullInFlight EXCEPT ![d] = TRUE]
          /\ pullGen' = [pullGen EXCEPT ![d] = devGen[d]]
          /\ pullRespCursor' = [pullRespCursor EXCEPT ![d] = serverCursor]
          /\ pullRespProgSeq' = [pullRespProgSeq EXCEPT ![d] = pSeq]
          /\ pullRespLibSeq' = [pullRespLibSeq EXCEPT ![d] = lSeq]
          /\ pullRespListSeq' = [pullRespListSeq EXCEPT ![d] = liSeq]
    /\ UNCHANGED <<serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
                   seenSeqs, duplicateSeqAllocated,
                   pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devMaxCursor, devGen,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Client processes GET /v1/sync/pull response.
 * Checks generation; if current, merges delta, advances devCursor monotonically, and clears devBusy.
 *)
DeliverPullResp(d) ==
    /\ pullInFlight[d]
    /\ IF pullGen[d] /= devGen[d]
       THEN UNCHANGED <<devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devCursor, devMaxCursor, devBusy>>
       ELSE LET nextCur == Max(devCursor[d], pullRespCursor[d])
            IN /\ devSeenProgSeq' = [devSeenProgSeq EXCEPT ![d] = Max(@, pullRespProgSeq[d])]
               /\ devSeenLibSeq' = [devSeenLibSeq EXCEPT ![d] = Max(@, pullRespLibSeq[d])]
               /\ devSeenListSeq' = [devSeenListSeq EXCEPT ![d] = Max(@, pullRespListSeq[d])]
               /\ devCursor' = [devCursor EXCEPT ![d] = nextCur]
               /\ devMaxCursor' = [devMaxCursor EXCEPT ![d] = Max(@, nextCur)]
               /\ devBusy' = [devBusy EXCEPT ![d] = FALSE]
    /\ pullInFlight' = [pullInFlight EXCEPT ![d] = FALSE]
    /\ pullGen' = [pullGen EXCEPT ![d] = 0]
    /\ pullRespCursor' = [pullRespCursor EXCEPT ![d] = 0]
    /\ pullRespProgSeq' = [pullRespProgSeq EXCEPT ![d] = 0]
    /\ pullRespLibSeq' = [pullRespLibSeq EXCEPT ![d] = 0]
    /\ pullRespListSeq' = [pullRespListSeq EXCEPT ![d] = 0]
    /\ UNCHANGED <<serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
                   seenSeqs, duplicateSeqAllocated,
                   pushAdvancedCursor, clearedPostClearProgress, devGen,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   clearState, clearGen, clearSeq>>

(*
 * Step 1 of ClearCloudHistory (Desktop src/app/sync.rs: confirm_clear_cloud_history,
 * iOS ios/Lumenfin/Core/AppStore.swift: clearCloudHistory):
 * Bumps devGen and sets devBusy BEFORE sending POST /v1/sync/history/clear,
 * invalidating any prior in-flight pull/push and blocking new pulls until clear completes.
 *)
StartClearCloudHistory(d) ==
    /\ clearState[d] = "idle"
    /\ devGen[d] < 1
    /\ LET nextGen == devGen[d] + 1
       IN /\ devGen' = [devGen EXCEPT ![d] = nextGen]
          /\ devBusy' = [devBusy EXCEPT ![d] = TRUE]
          /\ clearState' = [clearState EXCEPT ![d] = "waiting_server"]
          /\ clearGen' = [clearGen EXCEPT ![d] = nextGen]
          /\ clearSeq' = [clearSeq EXCEPT ![d] = 0]
    /\ UNCHANGED <<serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
                   seenSeqs, duplicateSeqAllocated,
                   pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devMaxCursor,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq>>

(*
 * Step 2 of ClearCloudHistory: Atomic server D1SyncDatabase.clearProgressHistory
 * via db.batch() (sync-server/src/db.ts). Preserves library, lists, list_items,
 * and release_notifications.
 *)
ServerExecClearCloudHistory(d) ==
    /\ clearState[d] = "waiting_server"
    /\ IF progRow.present /\ ~progRow.removed
       THEN /\ serverCursor < MaxSeq
            /\ LET nextSeq == serverCursor + 1
                   nextTs  == progRow.ts + 1
               IN /\ serverCursor' = nextSeq
                  /\ duplicateSeqAllocated' = (duplicateSeqAllocated \/ nextSeq \in seenSeqs)
                  /\ seenSeqs' = seenSeqs \cup {nextSeq}
                  /\ progRow' = [present |-> TRUE, ts |-> nextTs, seq |-> nextSeq, removed |-> TRUE]
                  /\ maxAcceptedProgTs' = Max(maxAcceptedProgTs, nextTs)
                  /\ clearSeq' = [clearSeq EXCEPT ![d] = nextSeq]
                  /\ clearState' = [clearState EXCEPT ![d] = "waiting_client"]
       ELSE /\ clearSeq' = [clearSeq EXCEPT ![d] = serverCursor]
            /\ clearState' = [clearState EXCEPT ![d] = "waiting_client"]
            /\ UNCHANGED <<serverCursor, duplicateSeqAllocated, seenSeqs,
                           progRow, maxAcceptedProgTs>>
    /\ UNCHANGED <<libRow, listRow, maxAcceptedListTs, pushAdvancedCursor, clearedPostClearProgress,
                   devCursor, devSeenProgSeq, devSeenLibSeq, devSeenListSeq, devMaxCursor, devGen, devBusy,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq,
                   clearGen>>

(*
 * Step 3 of ClearCloudHistory: Client receives clear response.
 * Checks generation, clears local history without advancing devCursor, and resets devBusy.
 * Detects if a concurrent pull slipped in after server clear and advanced devCursor past clearSeq
 * (which would wipe post-clear progress when clearing local history).
 *)
FinishClearCloudHistory(d) ==
    /\ clearState[d] = "waiting_client"
    /\ IF clearGen[d] /= devGen[d]
       THEN UNCHANGED <<clearedPostClearProgress, devSeenProgSeq, devBusy>>
       ELSE /\ clearedPostClearProgress' =
                 (clearedPostClearProgress \/ (devCursor[d] > clearSeq[d]))
            /\ devSeenProgSeq' = [devSeenProgSeq EXCEPT ![d] = Max(@, clearSeq[d])]
            /\ devBusy' = [devBusy EXCEPT ![d] = FALSE]
    /\ clearState' = [clearState EXCEPT ![d] = "idle"]
    /\ clearGen' = [clearGen EXCEPT ![d] = 0]
    /\ clearSeq' = [clearSeq EXCEPT ![d] = 0]
    /\ UNCHANGED <<serverCursor, progRow, libRow, listRow, maxAcceptedProgTs, maxAcceptedListTs,
                   seenSeqs, duplicateSeqAllocated, pushAdvancedCursor,
                   devCursor, devSeenLibSeq, devSeenListSeq, devMaxCursor, devGen,
                   pushInFlight, pushGen, pushRespCursor, pushRespApplied, pushRespProgSeq,
                   pullInFlight, pullGen, pullRespCursor, pullRespProgSeq, pullRespLibSeq, pullRespListSeq>>

Done ==
    /\ serverCursor = MaxSeq
    /\ \A d \in Devices :
        /\ ~pushInFlight[d]
        /\ ~pullInFlight[d]
        /\ clearState[d] \in {"idle", "waiting_server"}
    /\ UNCHANGED vars

Next ==
    \/ \E d \in Devices, ts \in 1..MaxTs : ExecuteUpsertProgress(d, ts)
    \/ \E d \in Devices : DeliverUpsertProgressResp(d)
    \/ \E d \in Devices : PushLibrary(d)
    \/ \E d \in Devices, ts \in 1..MaxTs : PushList(d, ts)
    \/ \E d \in Devices : ExecutePull(d)
    \/ \E d \in Devices : DeliverPullResp(d)
    \/ \E d \in Devices : StartClearCloudHistory(d)
    \/ \E d \in Devices : ServerExecClearCloudHistory(d)
    \/ \E d \in Devices : FinishClearCloudHistory(d)
    \/ Done

Spec == Init /\ [][Next]_vars

(*
 * Safety invariants
 *)

NoDuplicateServerSeq ==
    ~duplicateSeqAllocated

IosCursorMonotonic ==
    devCursor["ios"] >= devMaxCursor["ios"]

DesktopCursorMonotonic ==
    devCursor["desktop"] >= devMaxCursor["desktop"]

PushNeverAdvancesCursor ==
    ~pushAdvancedCursor

ClearNeverWipesPostClearProgress ==
    ~clearedPostClearProgress

ServerLwwMonotonic ==
    progRow.present => progRow.ts >= maxAcceptedProgTs

ServerListLwwMonotonic ==
    listRow.present => listRow.ts >= maxAcceptedListTs

NoSkippedProgressUpdate ==
    \A d \in Devices :
        (progRow.present /\ devCursor[d] >= progRow.seq) => devSeenProgSeq[d] >= progRow.seq

NoSkippedLibraryUpdate ==
    \A d \in Devices :
        (libRow.present /\ devCursor[d] >= libRow.seq) => devSeenLibSeq[d] >= libRow.seq

NoSkippedListUpdate ==
    \A d \in Devices :
        (listRow.present /\ devCursor[d] >= listRow.seq) => devSeenListSeq[d] >= listRow.seq

=============================================================================
