# Leash flows

Part of the [specification](SPEC.md). Data flow, screen flow and user flows, as diagrams
with the rules each one fixes. The diagrams are Mermaid and render on the forge and on
GitHub.

## 1. Data flow: from a byte to a screen, and back to an agent

```mermaid
flowchart LR
  subgraph HOST["a host"]
    direction LR
    subgraph AGENTS["agents"]
      H1["harness: owned"]
      H2["harness: wrapped"]
      H3["harness: observed"]
    end
    subgraph PRODUCERS["producers, each with its own key"]
      T["transcript readers"]
      W["interposer (wire)"]
      P["PTY holder"]
      F["file observer / watcher"]
      O["OS audit"]
      M["MCP proxy"]
      G["git"]
    end
    D["leashd"]
    C[("custody: original bytes by SHA-256")]
    S[("edge spool")]
  end
  subgraph HOME["home host"]
    HD["leashd (home)"]
    PG[("PostgreSQL: records, then projections")]
    A["arfd primary"]
  end
  WIT["arfd witness, another host"]
  UI["leash front end"]
  CLI["leash command line"]
  MCP["leash-mcp, for agents"]
  PROV["model providers"]

  H1 & H2 --> W --> PROV
  H1 & H2 & H3 --> T
  H1 & H2 --> P
  AGENTS --> F & O & M & G
  T & W & P & F & O & M & G -- "records + bytes" --> D
  D --> C
  D --> S -- "exactly once" --> HD
  HD --> PG
  D -- "signed observation" --> A -- "receipt" --> D
  A -- "retain, then co-sign" --> WIT
  PG -- "subscribe: result, then deltas" --> HD
  HD -- "Live API" --> UI & CLI & MCP
  UI & CLI -- "command, signed by the player" --> HD
  HD -- "say / interrupt / answer / launch" --> D --> H1 & H2
  MCP --> H1 & H2
```

Rules this fixes:

- Producers only write records. Meaning is added by projection in the store.
- Bytes go to custody before a record that names them is acknowledged.
- The front end talks to `leashd` and to nothing else.
- Control flows back down the same path it came up, and every command leaves a record.

### 1.1 Projection

```mermaid
flowchart LR
  R["record inserted"] --> K{"kind"}
  K -- "prompt, prose, thinking, usage" --> TURN["turns, events"]
  K -- "tool.call, tool.result, shell" --> CALL["tool calls"]
  K -- "exchange.*" --> X["exchanges"]
  K -- "fs.observation" --> ATT["attribution engine"]
  K -- "process, net" --> PROC["processes, connections"]
  K -- "decision, hold.*, breaker" --> GOV["decisions, holds, breakers"]
  K -- "claim, con, presence, vote, message" --> TABLE["the table"]
  K -- "memory.*, context.pack, relay" --> MEM["memory"]
  CALL & PROC & X --> ATT
  ATT --> FX["file effects, file versions"]
  ATT -- "no owner" --> GAP["gap record"]
  TURN & CALL & X & FX & GOV & TABLE & MEM --> IDX["search text, embeddings"]
  TURN & CALL & X & FX & GOV & TABLE & MEM --> N["notify subscribers"]
```

### 1.2 Reactive state in the front end

```mermaid
flowchart LR
  LA["Live API subscription"] -- "delta + cursor" --> ST["reactive store"]
  SIZE["window size"] --> VV["/view/columns, /view/rows"]
  ST -- "only the paths that changed" --> B["binding map"]
  B -- "scene commands: set a field, a value" --> SC["Nocturne scene"]
  VV --> SC
  SC -- "style rules guarded by /view/*" --> LAY["layout for this size"]
  SC --> FR["frame of cells"] --> TERM["terminal"] & WEB["web host"] & GOLD["golden-frame tests"]
  IN["key, pointer"] --> SC -- "intent" --> ACT["action"] -- "command" --> LA
  IN -- "view state only: selection, scroll" --> ST
```

A panel never fetches. It declares what it reads; the store keeps one subscription per
distinct query; a change re-evaluates only the bindings that read the changed path.

## 2. Screen flow

```mermaid
flowchart TB
  subgraph PLACES["places · digit keys"]
    PACK["1 pack"] --- AGENT["2 agent"] --- FILES["3 files"] --- GIT["4 git"] --- WIRE["5 wire"]
    PROOF["6 proof"] --- RULES["7 rules"] --- CHIEF["8 chief"] --- MEMORY["9 memory"] --- STRATA["0 strata"]
  end
  subgraph SHEETS["sheets · rise over any place"]
    LENS["lens · space"]
    HOLD["hold card · h"]
    LAUNCH["launch · n"]
    SEARCH["search · /"]
    CMD["commands · :"]
    TABLE["table · T"]
  end
  PACK -- "enter on a lane" --> AGENT
  AGENT -- "enter on a file row" --> FILES
  FILES -- "enter on a version" --> LENS
  LENS -- "f" --> FILES
  LENS -- "t" --> PROOF
  PROOF -- "enter on a link" --> WIRE
  PROOF -- "0" --> STRATA
  STRATA -- "2: flatten a plane" --> AGENT
  WIRE -- "R: the rule" --> RULES
  RULES -- "enter on a decision" --> PROOF
  HOLD -- "w: the bytes" --> WIRE
  CHIEF -- "h" --> HOLD
  GIT -- "enter on a commit's call" --> LENS
  MEMORY -- "enter on a source" --> AGENT
  PACK -- "hosts" --> HOSTS["hosts"]
  WIRE -- "models" --> MODELS["models"]
  LAUNCH -- "launched" --> AGENT
  SEARCH -- "enter on a result" --> LENS
```

Rules: a place is always one digit away. A sheet never replaces the place under it. Every
arrow is also available as a pivot from the selected object, and every pivot extends the
trail in the masthead.

## 3. User flows

### 3.1 "What did that tool call change?"

```mermaid
sequenceDiagram
  actor Op as operator
  participant UI as leash
  participant D as leashd
  Op->>UI: on Pack, move to a mark in rook's lane
  UI-->>Op: Moment reads the column out; the standing lens shows the call
  Op->>UI: space
  UI->>D: subscribe lens(tool call)
  D-->>UI: file effects, versions, processes, causes, receipt
  UI-->>Op: Lens: asked for 1 file, 3 changed, with grades
  Op->>UI: move to append.rs.orig (grade: gap, unowned)
  UI-->>Op: held 6,120 B, writer rustfmt, no call claims it
  Op->>UI: enter on append.rs
  UI-->>Op: File story: 44 versions, before and after of this one
  Op->>UI: r on v41
  UI->>D: command restore(v41), signed
  D-->>UI: record: v44 held first, then v41 written as v45
```

### 3.2 Answering a hold

```mermaid
sequenceDiagram
  participant Ag as vesper (codex)
  participant W as interposer
  participant A as arfd policy
  participant D as leashd
  actor Op as operator
  Ag->>W: stream carries tool call: git push --force
  W->>A: evaluate (wire point)
  A-->>W: HOLD, rule git.no-force-push
  W-->>Ag: the call is withheld; the stream waits
  W->>D: record decision, hold.opened
  D-->>Op: hold strip on every screen; station-board motion
  Op->>D: open the card (h)
  D-->>Op: action, rule, what it reaches, choices, clock
  Op->>D: Deny, with words for the agent (signed with the operator's key)
  D->>A: signed decision
  A-->>D: receipt
  D->>W: resolve
  W-->>Ag: refusal, with the rule and the operator's words
  Note over Ag,Op: on timeout the safe default applies and is recorded as such
```

### 3.3 Launching an agent

```mermaid
sequenceDiagram
  actor Op as operator
  participant UI as leash
  participant D as leashd (target host)
  participant Dr as driver
  participant W as interposer
  Op->>UI: n, then the five choices
  UI->>D: query: can this spec be honoured?
  D-->>UI: wrap, cell, capture and gaps, or a refusal with reasons
  UI-->>Op: Will run: the exact command and what will be captured
  Op->>UI: enter
  UI->>D: command launch(spec), signed
  D->>D: make worktree or cell; start observer; record launch
  D->>W: add route and placeholder key for this session
  D->>Dr: launch(spec) with the allow-listed environment
  Dr-->>D: running: pid, PTY, protocol channel
  D-->>UI: agent joins the pack, grade owned or wrapped
  Note over D,W: if the wrap cannot be confirmed by a first exchange, the agent is stopped (INV-12)
```

### 3.4 Delegating to the chief, and being briefed

```mermaid
sequenceDiagram
  actor Op as operator
  participant C as marlowe (chief)
  participant D as leashd
  participant Ag as agents
  Op->>C: "ship witness retention today"
  C->>D: leash.pack(), leash.memory.recall()
  C->>D: leash.delegate(rook, task) ... (within mandate)
  D->>Ag: prompts, by each agent's driver
  loop while the pack works
    C->>D: leash.feed(), leash.holds()
    C->>D: leash.pause(kepler) — within mandate, done and recorded
    C->>D: leash.answer(hold 0193) — outside mandate
    D-->>C: refused: must ask
    D-->>Op: hold stays with the operator
  end
  C-->>Op: BRIEF: three items, each linked to its records; one ask
  Op->>C: "yes, always, within ledger-core"
  Op->>D: mandate v4 (signed) adds the permission
```

### 3.5 Proving it

```mermaid
sequenceDiagram
  actor Op as operator
  participant UI as leash
  participant D as leashd
  participant V as proof library (offline)
  Op->>UI: t on a file version
  UI->>D: subscribe trace(object)
  D-->>UI: closure of refs upward and downward, with grades
  Op->>UI: v
  UI->>V: verify signatures, sequence, lineage; re-hash originals from custody
  V-->>UI: 9 of 9, no gap, 6 of 6; witness holds the same
  UI-->>Op: verified, with what it does not prove and against whom
  Op->>UI: x
  UI->>D: command export(bundle)
  D-->>Op: one file a third party verifies without Leash
```

### 3.6 Two operators, one pack

```mermaid
sequenceDiagram
  actor A as operator (you)
  actor B as operator (ines)
  participant D as leashd (home)
  participant Ag as vesper
  B->>D: attach from another machine (enrolled key)
  D-->>A: ines appears at the table, cursor on Proof
  A->>D: hold the con of rook
  B->>D: ask for the con of vesper
  D-->>B: given (no one held it)
  D-->>A: hold 0193 needs 1 operator
  B->>D: vote deny (signed)
  D-->>A: card shows ines: deny
  B->>D: answer hold: Deny, with words
  D->>Ag: delivered through vesper's driver
  A->>D: follow ines
  D-->>A: your view tracks hers until you move
```

### 3.7 The same table, from an agent's side

```mermaid
sequenceDiagram
  participant R as rook (agent)
  participant M as leash-mcp
  participant D as leashd
  participant K as kepler (agent)
  R->>M: leash.table()
  M->>D: query table for player rook
  D-->>R: players, claims, messages for me, rules that bind me, budget
  R->>M: leash.claim("append.rs", until 14:40)
  D-->>K: claim visible at kepler's next leash.table()
  K->>M: leash.say(rook, "line 212 is the bug")
  D-->>R: delivered at rook's next turn, as a message record
  R->>M: leash.recall("how do we start the mirror for e2e?")
  D-->>R: item (knowledge, corroborated ×2) with its source records
  R->>M: leash.ask(operator, "may I change the WitnessBehind type?")
  D-->>R: queued; the operator sees it on the party line
```

Agents receive records, with levels and sources. Nothing arrives as an instruction Leash
wrote.

### 3.8 Continuing across a context limit

```mermaid
sequenceDiagram
  participant S1 as session 1 (rook)
  participant D as leashd
  participant S2 as session 2 (rook)
  S1->>D: usage crosses 70% of the context window
  D->>D: record relay.threshold
  D->>D: build a context pack from the record (task, decided, open, knows, files)
  D->>S2: launch under the same agent identity, seeded with the pack
  S2->>D: leash.handoff.confirm(items taken up)
  D->>D: record relay.complete (INV-20)
  D->>S1: wind down: finish the turn, then end
```

## 4. Milestones on the flow

Which part of section 1 each milestone makes real.

| Milestone | Makes real |
| --- | --- |
| M0 Spine | Records, custody, store, projections for existing data, Live API, the reactive front end |
| M1 Graph | The attribution engine, every read screen, search, Strata |
| M2 Reins | Drivers, launch, the composer, the interposer and the wire |
| M3 Proof | Signing, arfd, the witness, verification, bundles, hosts |
| M4 Rules | Evaluation points, holds, breakers, authority |
| M5 Table | Players, seats, the con, claims, votes, the party line, `leash-mcp` |
| M6 Chief | The chief of staff, mandates, memory, context packs, relays |
| M7 Reach | `leashd` on other hosts, edge spools, remote launch |
| M8 Cells | Cells, micro-VMs, complete file capture with accounting, vault leases |
| M9 Surfaces | Deck editor, themes, web parity, Strata's full controls, accessibility |
