# ADR-0007: Render-ahead on Tracktion's graph

- Status: proposed (Dec 21, 2026): the plan asks for this ADR in M3. Building it waits until Stripline chains make big sessions heavy and the reference machines can measure it. AJ to accept or change.
- Date: 2026-12-21

## Context

The plan's performance goal: 48 tracks, each with a Stripline chain, play at 256 samples under 60% CPU on the 2018 Intel Mac mini. The 8-track, 64-sample low-latency test must also pass on the Windows PC. At a small device buffer, every track runs once per buffer, and the deadline is the buffer's length. Most tracks in a mix aren't being played live: they play clips. Their sound could be worked out earlier, in bigger blocks, on worker threads, which leaves the device buffer's deadline for the few tracks that can't wait.

What we have today:

- **Tracktion's graph** already spreads one block's nodes over a thread pool (`LockFreeMultiThreadedNodePlayer`), but every node still finishes within the device block. It has no notion of working ahead.
- **EditBinder rebuilds the edit on every song change.** So the graph shape changes only at a rebuild, which is a natural point to restart any working-ahead.
- **Freeze (M3)** already removes a track's plugin CPU entirely, by hand. Low latency mode (M3) already sorts tracks into "monitored" (armed, their stacks, the master) and the rest.
- **The audio thread rule:** no allocation, locks, I/O or logging while playing.

## Decision

Render-ahead is a **graph node the binder inserts**: a `RenderAheadNode` that wraps the subgraph of a track that isn't live.

- **Live** means any of these: armed or monitoring input; taking live MIDI (the listening instrument track); keyed from (sidechain) or fed by a live track; on the path from a live track to the master; or the master itself. Everything else is "ahead".
- **Working ahead.** An ahead track's subgraph runs on a worker thread up to a fixed window ahead of the playhead, about 100 ms, a few big blocks at a time. Its output goes into a lock-free single-producer, single-consumer ring sized at prepare time. On the audio thread, the node only copies the block whose timestamp matches the playhead.
- **Falling back.** When the ring doesn't hold the needed block, the node runs its subgraph in place, exactly as today. This happens after a seek, a loop jump, a tempo change, a rebuild, or a worker that fell behind. Render-ahead only ever saves work and never changes what is heard. Each fallback is counted in the metrics.
- **Changes during playback.** Parameter changes from the canvas already rebuild. Anything that reaches an ahead track without a rebuild (automation from M8, a modulator) is baked into the rendered blocks, so it is sample-exact. A hand on a control would be heard one window late, so touching a control on an ahead track makes that track live until it's let go.
- **Meters.** Meters for ahead tracks are measured when a block is rendered and shown when it plays (timestamped), so they stay in step with the sound.
- **Order.** Ahead tracks feed sends, busses and sidechains like any other track: their blocks are ready earlier, never later.

## Consequences

- Big sessions get the worker threads' whole time instead of one device buffer's, and the device buffer only has to cover the live tracks. This is the change that lets the Intel Mac mini meet the 48-track budget.
- The audio is the same either way. The test is a null: the same song rendered with render-ahead on and off, with seeks and loops on and off, must match below −120 dB.
- What's harder: deciding which tracks are live is a graph walk at each rebuild (the same one low latency mode does), and the ring and worker add memory: 100 ms × channels × tracks.
- Watch: plugins that aren't thread-safe across calls from different threads (some third-party plugins expect one thread). Those stay live, and the plugin scan records them.
- Built in a later performance milestone (the plan's D5 budgets). Until then, freeze and low latency mode cover heavy sessions by hand.
